//! `cargo xtask so`: build the products (implementation-plan.md §6 phase 4).
//!
//! 1. `crates/libc-so` as a static archive: `target/niji/libc.a`.
//!    Before both products are made from it, the library's own calls to `memcpy`, `memmove`
//!    and `memset` are pointed at its internal entries and made direct (D-X.15, `copies.rs`).
//! 2. The version script: every symbol the archive defines that `spec/abi/versions.tsv` gives a
//!    default version in `libc.so.6`, grouped by version node; then the native C ABI's symbols
//!    (`spec/abi/native.tsv`, D-X.10) in their nodes `NIJI_NATIVE_<n>`, each of which the
//!    archive must define; everything else is local (the C layer's `niji_sys_*` and the other
//!    internal `niji_*` names among it). Compat versions (`sym@VER` without `@@`) come from
//!    the generated `.symver` stubs of `csys/src/machine/compat_aliases.S` (`compat.rs`, LG-1),
//!    assembled here and linked into libc.so.6 only (R15-2); each is checked as exported.
//! 3. The shared object, linked from that archive with the script and soname `libc.so.6`:
//!    `target/niji/libc.so.6`. Its dynamic symbol table is then checked: every native symbol
//!    is exported as `name@@NIJI_NATIVE_<n>`, and no other `niji_` name is exported.
//! 4. The start object from `csys/src/machine/entry.S`: `target/niji/niji-crt1.o`, and from the
//!    same file the static-PIE start object `target/niji/niji-rcrt1.o` (D-27.10); the profiling
//!    start object for `-pg` programs from `csys/start/gcrt1.S`: `target/niji/niji-gcrt1.o`.
//!    SL-CRT: `niji-grcrt1.o` (the same file over the static-PIE start, for `-pg -static-pie`),
//!    and `niji-crti.o`, `niji-crtn.o`, `niji-Mcrt1.o` from `csys/start/<name>.S`.
//!    Then the link-time archive `target/niji/libc_nonshared.a` from `csys/nonshared/` (each
//!    member checked: it defines exactly its names, all hidden) and the installed `libc.so`
//!    linker script naming it with libc.so.6 and the loader (D-27.28).
//! 5. Placeholders (`placeholders.rs`, D-27.9): `libpthread.so.0`, `libdl.so.2`, `librt.so.1`, `libutil.so.1`,
//!    `libanl.so.1`, `libc_malloc_debug.so.0` from versions.tsv, their empty archives, and an
//!    empty `libresolv.a` (D-16.6: libresolv's symbols are in `libc.a`).
//!
//! 7. The libm products (`run_libm`, D-10.7; compat versions from `crates/libm-so/compat_aliases.S`, LG-4): `target/niji/libm.a` (one object of the math exports,
//!    everything else local) and `libm.so.6` (linked against `libc.so.6`; it cannot be loaded until
//!    phase 14), both checked with `nm`/`readelf`.
//!
//! One product build runs per tree at a time: `run_so_as` takes an exclusive `flock` on
//! `target/product/.lock` (a second `cargo xtask so` says so and waits). Every product is written
//! under a temporary name (`.<name>.tmp`) and renamed into place, so a reader never sees a
//! half-written archive, and the archives are checked (every member is ELF) before they are
//! published (XTASK-SO-ATOMIC; two concurrent builds had left `libc.a` with zeroed members).
//!
//! The product crate lives outside the workspace (a `no_std` cdylib), so it builds in its own
//! target directory, `target/product` (the interpreter, built with other flags, in `target/product/ld-pie`, so that
//! no build rebuilds another's dependencies: [`ProductBuild`]). The products go to `target/niji`, never to a directory
//! Cargo puts on `LD_LIBRARY_PATH` (`target/release`): a `libc.so.6` there would replace the
//! host's C library for every build script and test Cargo runs.

use crate::hotlists::Layout;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

mod version;
mod tag;
mod archive;
mod checks;
mod ld;
mod utils;
mod nonshared;
mod libm;
mod libc_so;
mod copyreloc;
#[cfg(test)]
mod tests;

pub(crate) use self::version::*;
pub(crate) use self::tag::*;
pub(crate) use self::archive::*;
pub(crate) use self::checks::*;
pub(crate) use self::ld::*;
pub(crate) use self::utils::*;
pub(crate) use self::nonshared::*;
use self::libm::*;
pub(crate) use self::libc_so::*;

// The compiler's dependency-output parser `crates/boundary/build.rs` uses (one copy for both).
include!("../../crates/boundary/csys_deps.rs");

/// Locale variables cleared before pinning `LC_ALL=C.UTF-8` on product build child processes.
const LOCALE_ENV: &[&str] = &[
    "LANG", "LANGUAGE", "LC_ADDRESS", "LC_COLLATE", "LC_CTYPE", "LC_IDENTIFICATION", "LC_MEASUREMENT",
    "LC_MESSAGES", "LC_MONETARY", "LC_NAME", "LC_NUMERIC", "LC_PAPER", "LC_TELEPHONE", "LC_TIME",
];

/// Pin a product-build child process to `LC_ALL=C.UTF-8`, removing inherited `LANG`, `LANGUAGE`, and `LC_*`
/// overrides so host locale settings cannot affect product bytes or cache keys.
pub(crate) fn pin_locale(cmd: &mut Command) -> &mut Command {
    for k in LOCALE_ENV {
        cmd.env_remove(k);
    }
    for (k, _) in std::env::vars_os() {
        if k.to_str().is_some_and(|s| s.starts_with("LC_")) {
            cmd.env_remove(k);
        }
    }
    cmd.env("LC_ALL", "C.UTF-8")
}

/// A [`Command`] for a product-build child with its locale pinned to `C.UTF-8` ([`pin_locale`]).
pub(crate) fn command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut cmd = Command::new(program);
    pin_locale(&mut cmd);
    cmd
}

pub(crate) fn run(cmd: &mut Command) -> Result<(), String> {
    let status = pin_locale(cmd).status().map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    if status.success() { Ok(()) } else { Err(format!("{cmd:?} failed: {status}")) }
}

/// [`run`], then its `step: so/<phase> <seconds>s` line (also when it failed): the cargo builds of `cargo xtask so`.
pub(crate) fn run_timed(phase: &str, cmd: &mut Command) -> Result<(), String> {
    let started = std::time::Instant::now();
    let r = run(cmd);
    println!("{}", phase_line(phase, started.elapsed()));
    r
}

/// The line one phase of `cargo xtask so` prints (PLANTS-BUILD-2): the gate's `step:` format ([`crate::steptime`]) with
/// the name `so/<phase>`, so a log reader that greps `step:` finds it and the gate's own summary, which leaves out
/// names with a `/` (they are parts of a step), does not count it twice.
fn phase_line(phase: &str, d: std::time::Duration) -> String {
    crate::steptime::line(&format!("so/{phase}"), d)
}

/// The phases of one `run_so_as`: each [`Phases::mark`] prints the time since the previous mark (or the start).
struct Phases(std::time::Instant);

impl Phases {
    fn mark(&mut self, phase: &str) {
        println!("{}", phase_line(phase, self.0.elapsed()));
        self.0 = std::time::Instant::now();
    }
}

/// XTASK-FILE-LOCK: an exclusive `flock` xtask holds, released (`LOCK_UN`) when dropped, before the file closes.
/// Closing alone is not enough: the lock belongs to the open file description, which a child another thread is
/// spawning shares from its fork until its exec, so the lock would outlive its holder by that window (D-X.1011).
/// Every file lock xtask takes is one of these ([`lock_exclusive`], [`try_lock_exclusive`]).
#[derive(Debug)]
pub(crate) struct FileLock(fs::File);

impl FileLock {
    /// The locked file (its metadata may be updated; the lock stays with this value).
    pub(crate) fn file(&self) -> &fs::File {
        &self.0
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        // An unlock that fails leaves the release to the close that follows.
        let _ = self.0.unlock();
    }
}

/// XTASK-FILE-LOCK: the exclusive `flock` of the open `file` when no other holder has it; `Ok(None)` when one does.
pub(crate) fn try_lock_exclusive(file: fs::File) -> std::io::Result<Option<FileLock>> {
    match file.try_lock() {
        Ok(()) => Ok(Some(FileLock(file))),
        Err(fs::TryLockError::WouldBlock) => Ok(None),
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

/// Take the exclusive `flock` of `<product>/.lock`, saying so when it has to wait. Two product builds in one tree
/// used to post-process the same archive at once and left `libc.a` with zeroed members (XTASK-SO-ATOMIC); the
/// second now waits for the first.
pub(crate) fn lock_product_dir(product: &Path) -> Result<FileLock, String> {
    fs::create_dir_all(product).map_err(|e| format!("{}: {e}", product.display()))?;
    lock_exclusive(&product.join(".lock"), "so: another product build")
}

/// Take the exclusive `flock` of the file `path` (made if absent), held until the returned lock is
/// dropped; when another holder has it, print `<who> holds <path>; waiting for it to finish` and wait.
pub(crate) fn lock_exclusive(path: &Path, who: &str) -> Result<FileLock, String> {
    let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    lock_file_exclusive(file, || eprintln!("{who} holds {}; waiting for it to finish", path.display())).map_err(|e| format!("{}: {e}", path.display()))
}

/// XTASK-FILE-LOCK: the exclusive `flock` of the open `file`, waiting for another holder (`waiting` is called first
/// when one holds it).
pub(crate) fn lock_file_exclusive(file: fs::File, waiting: impl FnOnce()) -> std::io::Result<FileLock> {
    match file.try_lock() {
        Ok(()) => return Ok(FileLock(file)),
        Err(fs::TryLockError::WouldBlock) => {}
        Err(fs::TryLockError::Error(e)) => return Err(e),
    }
    waiting();
    file.lock()?;
    Ok(FileLock(file))
}

/// The temporary name a product is written under before [`publish`] renames it into place
/// (same directory, so the rename is atomic): `<dir>/.<name>.tmp`. The product lock is held
/// while it exists, so one fixed name per product is enough and nothing piles up.
pub(crate) fn tmp_name(path: &Path) -> std::path::PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!(".{name}.tmp"))
}

/// Rename the finished `tmp` over `dst`: a reader sees the old product or the new one, never a
/// half-written file. An archive the build made gets the shadow-stack property on each member first.
pub(crate) fn publish(tmp: &Path, dst: &Path) -> Result<(), String> {
    // D-X.164: every archive libniji ships has the shadow-stack property on each member.
    if dst.extension().is_some_and(|e| e == "a") {
        crate::cetnote::mark_archive(tmp)?;
    }
    publish_verbatim(tmp, dst)
}

/// [`publish`] without touching the bytes: for files copied from an earlier build (`import`),
/// which must stay identical to the manifest they were checked against.
pub(crate) fn publish_verbatim(tmp: &Path, dst: &Path) -> Result<(), String> {
    fs::rename(tmp, dst).map_err(|e| format!("rename {} -> {}: {e}", tmp.display(), dst.display()))
}

/// The cargo profile the products are built with. `Fast` (`[profile.fast]`: thin LTO, 16 codegen
/// units) is for tests and iteration: a one-line change relinks in 20-40 s instead of 77-95 s.
/// `Release` (fat LTO, one codegen unit) is the shipped configuration: every benchmark, and anything
/// that measures speed, uses it, because performance numbers must come from what ships.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    Fast,
    Release,
}

impl Profile {
    /// The cargo profile name; also the directory below `target/product` that holds its output.
    pub fn name(self) -> &'static str {
        match self {
            Profile::Fast => "fast",
            Profile::Release => "release",
        }
    }

    /// The profile of the test paths (`cargo xtask so`, `test`, `affected`): `Fast`, unless
    /// `NIJI_FULL_PROFILE=1` forces the shipped one (a gate that wants fat-LTO products).
    pub fn for_tests() -> Profile {
        if std::env::var("NIJI_FULL_PROFILE").is_ok_and(|v| !v.is_empty() && v != "0") {
            Profile::Release
        } else {
            Profile::Fast
        }
    }
}

/// One `cargo rustc` build of a product crate as a static archive (XTASK-SO-NOCHANGE-PROFILE).
///
/// Cargo keeps one copy of each dependency per target directory and profile, whatever flags and environment built it,
/// and rebuilds it when the next build's differ (`CARGO_ENCODED_RUSTFLAGS`; until BUILD-TAG-NARROW also
/// `NIJI_BUILD_TAG`, which two library crates read with `option_env!`). The libc, libm and interpreter builds used to share `target/product`
/// with three different settings, so every `xtask so` rebuilt the shared crates three times: about 200 s of a 201 s
/// no-change build on a 4-core Zen 1 slot. So every build that shares a target directory sets the same flags and the
/// same tag, and the interpreter, whose flags differ (`-Crelocation-model=pie`), has a target directory of its own.
/// `so::tests::product_builds_sharing_a_target_directory_build_alike` holds the rule.
pub(crate) struct ProductBuild {
    /// The crate's manifest, relative to the workspace root.
    pub manifest: &'static str,
    /// The archive cargo writes, in `<target directory>/<profile>/`.
    pub archive: &'static str,
    /// The cargo target directory, relative to the product directory (`""`: the product directory itself).
    pub subdir: &'static str,
    /// The build's own flags, after the product flags every build gets (D-4.33).
    pub extra: Option<&'static str>,
}

/// `libc.a` and `libc.so.6` (step 1).
pub(crate) const LIBC_BUILD: ProductBuild = ProductBuild { manifest: "crates/libc-so/Cargo.toml", archive: "libc.a", subdir: "", extra: None };
/// `libm.a` and `libm.so.6` ([`run_libm`]): the libc build's flags and tag, so the two share their dependencies.
pub(crate) const LIBM_BUILD: ProductBuild = ProductBuild { manifest: "crates/libm-so/Cargo.toml", archive: "libm.a", subdir: "", extra: None };
/// libresolv.so.2's own code ([`libresolv_object`], LIBRESOLV-OWN-CODE): the libc build's flags and tag.
pub(crate) const LIBRESOLV_BUILD: ProductBuild = ProductBuild { manifest: "crates/libresolv-so/Cargo.toml", archive: "libresolv.a", subdir: "", extra: None };
/// The interpreter ([`run_ld`]): its own flags, so its own target directory.
pub(crate) const LD_BUILD: ProductBuild = ProductBuild { manifest: "crates/ld-so/Cargo.toml", archive: "libld_so.a", subdir: "ld-pie", extra: Some(LD_RUSTFLAGS) };

/// Cargo's switch, which overrides a host's `build.incremental` for every profile of the run.
pub(crate) const INCREMENTAL_ENV: &str = "CARGO_INCREMENTAL";
/// Set beside [`INCREMENTAL_ENV`] on a plants command: the product builds it starts remove [`INCREMENTAL_ENV`]
/// (D-X.279). Here, not in `plants`, so `plants` stays a leaf no other module uses.
pub(crate) const PLANTS_INCREMENTAL_MARK_ENV: &str = "NIJI_PLANTS_INCREMENTAL";

impl ProductBuild {
    /// The cargo target directory of this build in `product`.
    pub(crate) fn target_dir(&self, product: &Path) -> std::path::PathBuf {
        if self.subdir.is_empty() { product.to_path_buf() } else { product.join(self.subdir) }
    }

    /// The archive as cargo built it.
    pub(crate) fn raw_archive(&self, product: &Path, profile: Profile) -> std::path::PathBuf {
        self.target_dir(product).join(profile.name()).join(self.archive)
    }

    /// The `cargo rustc` command of this build in `product`. `rustflags` (measurement builds only, MEASURE-1) come
    /// after the build's own flags. No build tag: the links add it ([`tag_object`], BUILD-TAG-NARROW).
    pub(crate) fn command(&self, root: &Path, product: &Path, profile: Profile, rustflags: Option<&str>) -> Command {
        self.command_in(root, product, profile, rustflags, std::env::var_os(PLANTS_INCREMENTAL_MARK_ENV).is_some())
    }

    /// [`ProductBuild::command`]; `in_plants`: started by a plants command, whose incremental switch a product build
    /// never takes (D-X.279; the plants copy set it only where the caller had none, so removing it restores theirs).
    pub(crate) fn command_in(&self, root: &Path, product: &Path, profile: Profile, rustflags: Option<&str>, in_plants: bool) -> Command {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        let mut cmd = Command::new(cargo);
        cmd.current_dir(root).args(["rustc", "-q", "--profile", profile.name(), "--crate-type", "staticlib", "--manifest-path"]).arg(root.join(self.manifest)).arg("--target-dir").arg(self.target_dir(product));
        let debug = (profile == Profile::Release).then_some(RELEASE_DEBUG_RUSTFLAGS);
        let flags: Vec<&str> = self.extra.into_iter().chain(debug).chain(rustflags).collect();
        let flags = flags.join("\x1f");
        pin_locale(&mut cmd);
        cmd.env("CARGO_ENCODED_RUSTFLAGS", crate::align::encoded_rustflags(root, (!flags.is_empty()).then_some(flags.as_str())));
        if in_plants {
            cmd.env_remove(INCREMENTAL_ENV);
        }
        cmd
    }
}

/// Which profile built the products now in `target/niji` (`None`: unknown, or none built). The
/// marker is written last, after every product, and removed first, so a half-built set is unknown.
pub fn built_profile(root: &Path) -> Option<Profile> {
    products_profile(&root.join("target/niji"))
}

/// Which profile built the products in `dir` (a `target/niji`, or a copy that kept its `.profile` marker, such as
/// `~/wl/products/<key>`); `None`: no marker, or a name that is no profile.
pub fn products_profile(dir: &Path) -> Option<Profile> {
    match fs::read_to_string(dir.join(".profile")).ok()?.trim() {
        "fast" => Some(Profile::Fast),
        "release" => Some(Profile::Release),
        _ => None,
    }
}

/// The interpreter's and `ldconfig`'s cargo builds, started beside the libc build (PLANTS-BUILD-SLOWDOWN). Their
/// crates build as one codegen unit each ([`LD_RUSTFLAGS`]), so mostly on one thread: after a change to the library
/// crates each took about 50 s on the Skylake-SP build host, after the libc and libm builds and one after the other.
/// Their output is dropped: [`run_ld`] and [`run_ldconfig`] run the same commands again, which cargo answers from
/// these builds (replaying their warnings) or redoes, and they report any failure. Dropping this waits for the
/// builds, so none outlives `run_so_as`, on an error path too.
struct EarlyBuilds(Option<std::thread::JoinHandle<()>>);

impl EarlyBuilds {
    /// `ld` and `tools`: whether the build makes the interpreter and the freestanding tools (SO-MUTANT-PRODUCTS).
    fn start(root: &Path, product: &Path, profile: Profile, ld: bool, tools: bool) -> EarlyBuilds {
        let cmds: Vec<(&str, Command)> = [("early-cargo-ld", &LD_BUILD, ld), ("early-cargo-ldconfig", &LDCONFIG_BUILD, tools), ("early-cargo-localedef", &LOCALEDEF_BUILD, tools)].into_iter().filter(|(_, _, on)| *on).map(|(n, b, _)| (n, b.command(root, product, profile, None))).collect();
        EarlyBuilds(Some(std::thread::spawn(move || {
            for (phase, mut c) in cmds {
                let started = std::time::Instant::now();
                let _ = c.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
                // Beside the libc build, so these seconds overlap the other phases' (named `early-` for that).
                println!("{}", phase_line(phase, started.elapsed()));
            }
        })))
    }
}

impl Drop for EarlyBuilds {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            let _ = h.join();
        }
    }
}

/// The data products: the charmaps, the locale charmaps and the locale sources, which read the source tree and no
/// built product. PIPELINE-TEST-TIME-1127: they were written one after the other after the last library build
/// (15-29 s on the Zen 1 build host, 48 CPUs, `cargo run -p niji-charmaps` and `gzip -9n` per file among them), on
/// the build's critical path; now a thread writes them from the start, beside the library builds, and
/// [`EarlyData::wait`] joins it before the placement check, so every later step sees the same files as before.
/// Dropping this waits for the thread, so none outlives `run_so_as`, on an error path too.
struct EarlyData(Option<std::thread::JoinHandle<Result<Vec<String>, String>>>);

impl EarlyData {
    fn start(root: &Path, release: &Path) -> EarlyData {
        let (root, release) = (root.to_path_buf(), release.to_path_buf());
        EarlyData(Some(std::thread::spawn(move || {
            let started = std::time::Instant::now();
            let r = write_data_products(&root, &release);
            // Beside the library builds, so these seconds overlap the other phases' (named `early-` for that).
            println!("{}", phase_line("early-data", started.elapsed()));
            r
        })))
    }

    /// The data products' lines for the log, once they are all written; the first error otherwise.
    fn wait(mut self) -> Result<Vec<String>, String> {
        match self.0.take().map(std::thread::JoinHandle::join) {
            Some(Ok(r)) => r,
            Some(Err(_)) => Err("so: the thread writing the charmaps and locale sources panicked".into()),
            None => Ok(Vec::new()),
        }
    }
}

impl Drop for EarlyData {
    fn drop(&mut self) {
        if let Some(h) = self.0.take() {
            let _ = h.join();
        }
    }
}

/// Write the data products into `release`; returns the log line of each.
fn write_data_products(root: &Path, release: &Path) -> Result<Vec<String>, String> {
    let mut lines = Vec::new();
    // SYS-ICONV-COVERAGE: the charmaps generated from public mapping tables, which the system
    // packages install for iconv_open (D-6.8's directory).
    let n = crate::charmaps::write(root, &release.join("charmaps"))?;
    lines.push(format!("so: target/niji/charmaps ({n} charmaps from spec/encoding/charmaps.tsv)"));
    // LOCALE-CHARMAPS-GEN: the charmaps of the built-in codecs, which `locales` ships for localedef.
    let n = crate::charmaps::write_generated(root, &release.join("locale-charmaps"))?;
    lines.push(format!("so: target/niji/locale-charmaps ({n} charmaps read off the built-in codecs, gzipped)"));
    // LOCALE-SOURCES-GEN (D-31.27): the locale sources generated from Unicode CLDR, which
    // `locales` ships in /usr/share/i18n/locales. Written afresh, so a name the generator no
    // longer writes leaves no stale product behind.
    let sources = release.join("locale-sources");
    match std::fs::remove_dir_all(&sources) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", sources.display())),
        _ => {}
    }
    let n = crate::locales::write(root, &sources)?;
    lines.push(format!("so: target/niji/locale-sources ({n} locale sources from Unicode CLDR {})", crate::locales::CLDR));
    Ok(lines)
}

/// `cargo xtask so`: the products with the test profile (see `Profile::for_tests`).
pub fn run_so(root: &Path) -> Result<(), String> {
    run_so_as(root, Profile::for_tests())
}

/// PRECHECK-WASTE-CHECKS: whether this tree's products can be had without a build: [`Have::Built`] when
/// `target/niji` holds them (its manifest's tag, clean head, toolchain and profile are this tree's, as an import
/// checks them: a gate run leaves them so), [`Have::Cached`] when `cargo xtask so` would restore them from the
/// product cache (a copy, seconds) rather than build them (minutes); otherwise why not.
pub(crate) fn products_current(root: &Path) -> Result<Have, String> {
    let layout = Layout::from_env()?;
    let release = root.join("target/niji");
    let want = crate::import::header(root, build_tag(root), &format!("{} {}", Profile::for_tests().name(), layout.name()));
    if let Ok(text) = fs::read_to_string(release.join(crate::import::MANIFEST))
        && let Ok((got, _)) = crate::import::parse_manifest(&text)
        && crate::import::header_errors(&want, &got).is_empty()
    {
        return Ok(Have::Built);
    }
    products_cached(root, layout).map(|()| Have::Cached)
}

/// How [`products_current`] found the products.
#[derive(Debug, PartialEq)]
pub(crate) enum Have {
    Built,
    Cached,
}

/// `Ok` when the product cache holds this tree's set. The headers are staged into a scratch directory and the set
/// key taken there as the build takes it, so nothing in `target/niji` or the cache changes.
fn products_cached(root: &Path, layout: Layout) -> Result<(), String> {
    let scratch = root.join("target/waste/probe-release");
    let _ = fs::remove_dir_all(&scratch);
    fs::create_dir_all(&scratch).map_err(|e| format!("{}: {e}", scratch.display()))?;
    crate::headers::stage(root, &scratch)?;
    let env = |k: &str| std::env::var(k).ok();
    let ctx = crate::so_cache::Ctx::of_process(root, &env, format!("{} {}", Profile::for_tests().name(), layout.name()))?;
    let present = crate::so_cache::set_present(&ctx, &scratch);
    let _ = fs::remove_dir_all(&scratch);
    match present? {
        true => Ok(()),
        false => Err("this tree's products are not in the product cache (`cargo xtask so` would build them)".into()),
    }
}

/// SO-MUTANT-PRODUCTS: `cargo xtask so --products <set>`, the test profile's build of `set` only ([`run_so_only`]).
pub fn run_so_products(root: &Path, set: &Products) -> Result<(), String> {
    run_so_only(root, Profile::for_tests(), Some(set))
}

/// XTASK-STALE-PRODUCTS: the top-level directories of `target/niji` that other commands write and a product build
/// leaves alone: `bench/` (`cargo xtask bench`), `native/` (the link helpers of `cargo xtask native-examples`) and
/// `rust/`, `rust-test/` (`cargo xtask rust-dylib`).
pub(crate) const OTHER_COMMANDS: &[&str] = &["bench", "native", "rust", "rust-test"];

/// XTASK-STALE-PRODUCTS: a product build owns `target/niji` except [`OTHER_COMMANDS`]. It starts by removing every
/// other entry there (files, links and directories, the dot files included), so the set it ends with is exactly what
/// this build made or imported: a product an earlier build of another tree left (a program no step of this tree
/// makes) cannot be read as built by the manifest lint, the products manifest, an import or a test. No step skips a
/// product it finds already there (each writes its products afresh on every build), so this rebuilds nothing.
/// Returns the names removed, sorted; [`print_dropped`] names those the build did not make again.
pub(crate) fn clear_products(release: &Path) -> Result<Vec<String>, String> {
    let mut removed = Vec::new();
    for e in fs::read_dir(release).map_err(|e| format!("{}: {e}", release.display()))? {
        let e = e.map_err(|e| format!("{}: {e}", release.display()))?;
        let name = e.file_name().to_string_lossy().into_owned();
        if OTHER_COMMANDS.contains(&name.as_str()) {
            continue;
        }
        let path = e.path();
        let is_dir = e.file_type().map_err(|er| format!("{}: {er}", path.display()))?.is_dir();
        let r = if is_dir { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
        r.map_err(|er| format!("so: cannot remove the earlier product {}: {er}", path.display()))?;
        removed.push(name);
    }
    removed.sort();
    Ok(removed)
}

/// The names [`clear_products`] removed that the finished build did not make again: products of an earlier tree.
pub(crate) fn dropped_products(release: &Path, cleared: &[String]) -> Vec<String> {
    cleared.iter().filter(|n| release.join(n).symlink_metadata().is_err() && !n.starts_with('.')).cloned().collect()
}

/// The first step of a product build on `release` (`target/niji`): the set is unfinished (no profile marker, no
/// layout marker, no manifest) until the build's last steps write them again, and it holds no product of an earlier
/// build ([`clear_products`], whose names it returns).
fn begin_products(release: &Path) -> Result<Vec<String>, String> {
    fs::create_dir_all(release).map_err(|e| e.to_string())?;
    let _ = fs::remove_file(release.join(".profile"));
    // LAYOUT-TRACE-AT-BUILD: a set built now names its lists only if this run traced (or skipped) the layout.
    let _ = fs::remove_file(release.join(crate::hotlists::MARKER));
    // CI-PRODUCTS-ONCE: the set is unfinished until its manifest is written again, at the end.
    crate::import::remove_manifest(release);
    // XTASK-STALE-PRODUCTS: the set this build ends with is only what it makes (or imports).
    clear_products(release)
}

fn print_dropped(release: &Path, cleared: &[String]) {
    let dropped = dropped_products(release, cleared);
    if !dropped.is_empty() {
        println!("so: removed {} earlier product(s) no step of this tree makes: {}", dropped.len(), dropped.join(", "));
    }
}

pub fn run_so_as(root: &Path, profile: Profile) -> Result<(), String> {
    run_so_only(root, profile, None)
}

/// The product build of `profile`: every product, or (SO-MUTANT-PRODUCTS) with `only`, the groups of that set, the
/// other products left as the finished full set in `target/niji` holds them ([`partial_refused`] says when that
/// cannot be: then every product is built). A partial set is never imported or cached: its manifest's profile line
/// names the set (`<profile> <layout> partial <set>`), and [`BASELINE_LIST`] lists the products it left.
pub fn run_so_only(root: &Path, profile: Profile, only: Option<&Products>) -> Result<(), String> {
    let made = build_so_only(root, profile, only)?;
    // After the build and its cache store: each page_faults mode's traced set against a base (D-X.276).
    crate::tracedset::check(root, profile.name(), made)
}

/// How `target/product/<profile>`'s lists came to be: a full build or a product-cache restore writes all of them;
/// a partial build writes libc.so.6's only with `ld` in its set; an import writes none.
fn build_so_only(root: &Path, profile: Profile, only: Option<&Products>) -> Result<crate::tracedset::Made, String> {
    // One product build per tree at a time; the lock is held to the end of this function.
    let _lock = lock_product_dir(&root.join("target/product"))?;
    let made = build_so_locked(root, profile, only)?;
    // Every way the products arrive (built, restored, imported) ends with their modes set (D-X.254).
    let release = root.join("target/niji");
    let n = crate::product_modes::settle(&release)?;
    println!("so: product modes set (0755 programs, shared objects and directories, 0644 data): {n} changed");
    let left = crate::product_modes::writable(&release)?;
    if !left.is_empty() {
        return Err(format!("so: {} product(s) still group- or other-writable, first: {:?}", left.len(), &left[..left.len().min(5)]));
    }
    Ok(made)
}

/// [`build_so_only`] under the product lock, before the modes are set.
fn build_so_locked(root: &Path, profile: Profile, only: Option<&Products>) -> Result<crate::tracedset::Made, String> {
    use crate::tracedset::Made;
    let product = root.join("target/product");
    let release = root.join("target/niji");
    // PLANTS-BUILD-2: a `step: so/<phase> <seconds>s` line per phase (the `so/cargo-*` and `so/early-cargo-*` lines are
    // parts of the phases that hold them, or beside them), so a phase that grows shows in every plants and gate log.
    let (mut phases, run_started) = (Phases(std::time::Instant::now()), std::time::Instant::now());
    // LAYOUT-TRACE-DEFAULT: every product build traces its own layout unless the switch says otherwise.
    let layout = Layout::from_env()?;
    // CI-PRODUCTS-ONCE: what this build is made from, compared by an import and written into the manifest.
    let tag = build_tag(root);
    let mut built_from = crate::import::header(root, tag.clone(), &format!("{} {}", profile.name(), layout.name()));
    // SO-MUTANT-PRODUCTS: a partial build keeps the finished set's other products, so it clears nothing.
    let only = only.and_then(|set| match partial_refused(&release, &built_from, layout, set) {
        None => Some(set),
        Some(why) => {
            println!("so: --products {set}: every product is built: {why}");
            None
        }
    });
    let want = |g: Group| only.is_none_or(|set| set.has(g));
    let (cleared, before) = match only {
        None => (begin_products(&release)?, None),
        Some(set) => {
            let _ = fs::remove_file(release.join(".profile"));
            crate::import::remove_manifest(&release);
            let _ = fs::remove_file(release.join(BASELINE_LIST));
            built_from.profile = format!("{} partial {set}", built_from.profile);
            println!("so: --products {set}: a partial build; the other products stay as the full build left them (listed in {BASELINE_LIST})");
            (Vec::new(), Some(identities(&release)?))
        }
    };
    println!("so: profile {}", profile.name());
    if only.is_none() && crate::import::try_import(&release, &built_from)? {
        print_dropped(&release, &cleared);
        println!("{}", phase_line("total", run_started.elapsed()));
        return Ok(Made::Imported);
    }
    // The headers programs compile against (plan/headers.md 2.4, staging): no build input, so first. Before the
    // product cache's key, which takes them (they copy the host's kernel UAPI headers) by content.
    crate::headers::stage(root, &release)?;
    phases.mark("headers-gen");
    // XTASK-SO-PRODUCT-CACHE: a set whose every input is that of an earlier full build is restored, not rebuilt.
    let env = |k: &str| std::env::var(k).ok();
    let sets = match crate::so_cache::Ctx::of_process(root, &env, format!("{} {}", profile.name(), layout.name())) {
        // SO-MUTANT-PRODUCTS: a partial set is neither restored nor stored.
        _ if only.is_some() => None,
        Ok(ctx) => crate::so_cache::Sets::open(root, &ctx, &release),
        Err(e) => {
            println!("so: product cache not usable ({e}): every product built");
            None
        }
    };
    if let Some(s) = &sets {
        if s.restore(&release, &product, profile.name())? {
            crate::import::write_manifest(&release, &built_from)?;
            phases.mark("cache-restore");
            print_dropped(&release, &cleared);
            println!("{}", phase_line("total", run_started.elapsed()));
            return Ok(Made::Full);
        }
        // A partial restore leaves copies behind: the build starts from the staged headers again.
        clear_products(&release)?;
        crate::headers::stage(root, &release)?;
        // PRODUCT-CACHE-KEY-INPUTS: the key takes the product inputs only, so this build's opens of tree files are
        // watched; a set or trace is stored only when every one lies in the key.
        crate::so_cache::watch_reads(root);
    }
    phases.mark("cache-key");
    let early = EarlyBuilds::start(root, &product, profile, want(Group::Ld), want(Group::Tools));
    let data = EarlyData::start(root, &release);
    if layout == Layout::Traced {
        println!("so: trace-at-build (the default; {}=ungrouped opts out): the start-up layout comes from a trace of this build", crate::hotlists::TRACE_ENV);
    }

    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    // SO-MUTANT-PRODUCTS: the libc chain (steps 1 to 4), its summary lines printed after the placeholders as before.
    let relink: std::cell::RefCell<Option<LibcRelink>> = std::cell::RefCell::new(None);
    let mut libc_chain = || -> Result<Vec<String>, String> {
        // 1. The archive, with its definitions made overridable (D-X.14).
        let (archive, weak, copies) = build_archive_locked(root, &product, &release.join("libc.a"), None, profile, layout)?;
        phases.mark("libc-archive");

        // 2. The compat versions (LG-1, `compat.rs`): their stubs are assembled here and linked into
        //    libc.so.6 only, never archived (R15-2); every stub's target must be defined by libc.a.
        let compat_obj = product.join("compat_aliases.o");
        run(Command::new(&cc).arg("-c").arg(root.join(crate::compat::FILE)).arg("-o").arg(&compat_obj))?;
        let compat = crate::compat::entries(root)?;
        let mut have = defined(&archive)?;
        let missing: Vec<String> = compat.iter().filter(|e| !have.contains(&e.target)).map(|e| format!("{}@{} -> {}", e.name, e.version, e.target)).collect();
        if !missing.is_empty() {
            return Err(format!("libc.a does not define the target of {} compat versions: {}", missing.len(), missing.join(", ")));
        }
        have.extend(defined(&compat_obj)?);
        // LIBC-DATA-STARTUP-PAGES (D-X.224): the compat object's relocated `.data` objects (the old ctype table
        // pointers) join the written start-up cluster too; this object is linked into libc.so.6 only. Exported
        // `.data` objects join it as well: the loader reads each one a program copy-relocates at its start.
        let scopes = libc_scopes(root)?;
        crate::coldbss::move_relocated_data_object(&compat_obj, &exported_names(&scopes))?;
        // BUILD-TAG-NARROW: `__niji_build_tag@NIJI_PRIVATE` (D-27.22), in the start-up read-only group (LAYOUT-DYN-PHASE).
        let tag_obj = tag_object(&cc, &product, "libc-so-tag", crate::startup_ro::SECTION, &tag)?;
        have.extend(defined(&tag_obj)?);
        // The opted-in registrations (D-27.29): `name@NIJI_OWNER_1` shims, libc.so.6 only. Their
        // targets are the library's own `niji_owner_*` entries (local).
        let owner_obj = product.join("owner.o");
        run(Command::new(&cc).arg("-c").arg(root.join(OWNER_SHIMS)).arg("-o").arg(&owner_obj))?;

        // 3. The version script.
        let (script, count) = version_script(root, &have)?;
        let map = product.join("libc.map");
        fs::write(&map, script).map_err(|e| e.to_string())?;

        // 3. The shared object, linked from the archive as rustc built it (not the weakened copy:
        //    D-X.14 concerns static links only) with only our version script (rustc's own cdylib
        //    script would make every export unversioned). Unreferenced code is dropped.
        //    glibc's WEAK exports (versions.tsv `scope`) are weak definitions in the input, so the
        //    exported binding matches (checked below).
        let so_final = release.join("libc.so.6");
        let so = tmp_name(&so_final);
        let so_input = product.join("libc-so-input.a");
        prepare_libc_so_input(&archive, &product, "", &so_input, &scopes)?;
        // Both links of the library (libc.so.6 and the opt-in's libc-owner.so) define the forwarding
        // aliases (SL-SONAMES) the version script names.
        let defsyms = forward_defsyms(root, &have)?;
        // LAYOUT-DYN-PHASE (D-X.133): the start-up read-only group's anchor (entry.S with -DNIJI_LIBC_SO), the
        // first input of both links, so the group starts on its alignment (as the start object does in a program).
        let rodata1_align = crate::startup_ro::cluster_aligns(&archive)?.into_iter().find(|(d, _)| *d == "NIJI_RODATA1_ALIGN").map_or(crate::startup_ro::ALIGN, |(_, a)| a);
        let anchor = product.join("libc-so-anchor.o");
        run(Command::new(&cc).arg("-c").arg("-DNIJI_LIBC_SO").arg(format!("-DNIJI_RODATA1_ALIGN={rodata1_align}")).arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&anchor))?;
        // D-22.21: the unwinder entries' form that returns 0 (the C layer leaves the file out of the product).
        let unwinder = product.join("libc-so-unwinder.o");
        run(Command::new(&cc).arg("-c").arg(root.join(UNWINDER_SRC)).arg("-o").arg(&unwinder))?;
        // LAYOUT-RO-STABLE (D-X.143): the group leads the read-only data in both links;
        // the zero lead (D-X.288) before it starts the segment on the text's next page.
        let ro_first = product.join("libc-rodata1-first.ld");
        let ro_lead = ro_lead_object(&cc, &product)?;
        fs::write(&ro_first, RODATA1_FIRST).map_err(|e| format!("{}: {e}", ro_first.display()))?;
        // DYN-START-RING: one executable segment whatever the size of the tables before the text.
        let plt_after = product.join("libc-plt-after-text.ld");
        fs::write(&plt_after, PLT_AFTER_TEXT).map_err(|e| format!("{}: {e}", plt_after.display()))?;
        // LDSO-NO-TAIL-ZERO (D-X.252): the writable segment's file part ends on a page, so the loader zeroes nothing.
        let rw_end = product.join("libc-rw-page-end.ld");
        fs::write(&rw_end, RW_FILE_TO_PAGE_END).map_err(|e| format!("{}: {e}", rw_end.display()))?;
        // RELRO's relocated sections on the fewest pages.
        let relro_last = product.join("libc-relro-dynamic-last.ld");
        fs::write(&relro_last, RELRO_DYNAMIC_LAST).map_err(|e| format!("{}: {e}", relro_last.display()))?;
        // LIBC-SELF-BIND (D-27.76): the library's own function references bind at link time, but for the malloc family.
        let dyn_list = product.join("libc-preemptible.list");
        fs::write(&dyn_list, libc_dynamic_list()).map_err(|e| format!("{}: {e}", dyn_list.display()))?;
        let link_libc = |owner: &Path, out: &Path, extra: &[&str]| -> Result<Vec<std::ffi::OsString>, String> {
            let mut c = Command::new(&cc);
            c
                .args(["-shared", "-nostdlib", "-Wl,--gc-sections", "-Wl,-z,now", "-Wl,-z,relro", "-Wl,--hash-style=gnu"]).arg(crate::cetnote::LINK_FLAG)
                // LD-RELR-LOOP (ruling #7402): the relative relocations as DT_RELR words, applied an entry
                // at a time by the loader's RELR pass, instead of 24-byte RELA entries.
                .arg("-Wl,-z,pack-relative-relocs")
                .arg(format!("-Wl,--dynamic-list={}", dyn_list.display()))
                .arg("-Wl,--dynamic-list-data")
                .arg(format!("-Wl,-T,{}", ro_first.display()))
                .arg(format!("-Wl,-T,{}", plt_after.display()))
                .arg(format!("-Wl,-T,{}", rw_end.display()))
                .arg(format!("-Wl,-T,{}", relro_last.display()))
                .args(extra)
                .arg(format!("-Wl,--version-script={}", map.display()))
                .arg("-Wl,-soname,libc.so.6")
                .args(&defsyms)
                .arg(&anchor)
                .arg(&ro_lead)
                .arg(&tag_obj)
                .arg("-Wl,--whole-archive")
                .arg(&so_input)
                .arg("-Wl,--no-whole-archive")
                .arg(&compat_obj)
                .arg(&unwinder)
                .arg(owner)
                .arg("-lgcc")
                .arg("-o")
                .arg(out);
            let args = c.get_args().map(std::ffi::OsStr::to_os_string).collect();
            run(&mut c)?;
            Ok(args)
        };
        let args = link_libc(&owner_obj, &so, &[])?;
        let checks = LibcSoChecks { rodata1_align, compat, have, relro_pages: relro_bound(profile), ratchets: RatchetMode::from_env()? };
        let native = check_libc_so(root, &so, &checks)?;
        // D-X.244: the release library reads its own Rust statics directly (the fast profile cannot).
        if profile == Profile::Release {
            let got = crate::gotdata::check(&so_input, &so)?;
            // D-X.1002: the string-table ratchet (the page bound is check_libc_so's, on both links).
            check_string_ratchet(&so_input, checks.ratchets)?;
            println!("so: no Rust static reached through the GOT; GOT loads kept: {} of exported data, {} of named C, assembly and linker objects (D-X.244)", got.exported, got.allowed);
        }
        // LAYOUT-DYN-TRACE: the link again after the interpreter's trace, from libc.so.6's own layout ([`relayout_libc_so`]).
        *relink.borrow_mut() = Some(LibcRelink { cc: cc.clone(), args, input: so_input.clone(), out: so.clone(), scopes, checks });
        // The 64-byte entry alignment (D-4.33) is contract FN-ALIGN-EXPORTS, checked with the others at the end.
        publish(&so, &so_final)?;
        // The opt-in's link-time interface (D-27.29): the same link with the three entries at the
        // DEFAULT version of NIJI_OWNER_1, so a module linked against it binds them there, and
        // every other name as libc.so.6 exports it (one soname: the link editor loads one object
        // per soname, so a partial stub next to libc.so.6 would hide the library). Link time
        // only: the module's DT_NEEDED libc.so.6 is the library above at run time.
        let owner_link_obj = product.join("owner-link.o");
        run(Command::new(&cc).arg("-c").arg("-DNIJI_OWNER_LINK_STUB").arg(root.join(OWNER_SHIMS)).arg("-o").arg(&owner_link_obj))?;
        let owner_dir = release.join("niji-owner");
        fs::create_dir_all(&owner_dir).map_err(|e| format!("{}: {e}", owner_dir.display()))?;
        let stub = owner_dir.join("libc-owner.so");
        let staged = tmp_name(&stub);
        link_libc(&owner_link_obj, &staged, &["-Wl,--strip-all"])?;
        publish(&staged, &stub)?;
        phases.mark("libc-link");

        // 4. The start object.
        build_crt1(root, &cc, &release)?;
        // The static-PIE start object (D-27.10): the same file, calling the relocating start.
        let rcrt1 = tmp_name(&release.join("niji-rcrt1.o"));
        run(Command::new(&cc).arg("-c").arg("-DNIJI_STATIC_PIE").arg(root.join("csys/src/machine/entry.S")).arg("-o").arg(&rcrt1))?;
        start_object_pc_relative(&rcrt1)?;
        check_start_file(&rcrt1)?;
        publish(&rcrt1, &release.join("niji-rcrt1.o"))?;
        // The profiling start object for `-pg` programs (GCRT1-START): the same `_start`, plus
        // `__gmon_start__` in `.preinit_array` (monstartup over the text, atexit(_mcleanup)).
        let gcrt1 = tmp_name(&release.join("niji-gcrt1.o"));
        run(Command::new(&cc).arg("-c").arg(root.join("csys/start/gcrt1.S")).arg("-o").arg(&gcrt1))?;
        check_start_file(&gcrt1)?;
        publish(&gcrt1, &release.join("niji-gcrt1.o"))?;
        // SL-CRT: the `-pg -static-pie` start object, the same file over the static-PIE `_start`
        // (checked like `niji-rcrt1.o`), and the objects every driver link adds: crti.o and crtn.o
        // (the `.init`/`.fini` prologue and epilogue) and Mcrt1.o (no content: no driver names it).
        let grcrt1 = tmp_name(&release.join("niji-grcrt1.o"));
        run(Command::new(&cc).arg("-c").arg("-DNIJI_STATIC_PIE").arg(root.join("csys/start/gcrt1.S")).arg("-o").arg(&grcrt1))?;
        start_object_pc_relative(&grcrt1)?;
        check_start_file(&grcrt1)?;
        publish(&grcrt1, &release.join("niji-grcrt1.o"))?;
        for name in START_FILES {
            let out = tmp_name(&release.join(format!("niji-{name}.o")));
            run(Command::new(&cc).arg("-c").arg(root.join(format!("csys/start/{name}.S"))).arg("-o").arg(&out))?;
            publish(&out, &release.join(format!("niji-{name}.o")))?;
        }
        // The link-time archive and the installed `libc.so` script (D-27.28).
        build_nonshared(root, &cc, &release)?;
        phases.mark("crt");
        let redirected: Vec<String> = copies.redirected.iter().map(|(n, c)| format!("{n} {c}")).collect();
        let kept: usize = copies.kept.values().sum();
        Ok(vec![
            format!("so: internal copies (D-X.15): {} references to the internal entries (redirected now: {}; made relaxable: {}), {kept} other uses of memcpy/memmove/memset kept", copies.internal, redirected.join(", "), copies.relaxable_internal),
            format!("so: GOT calls, jumps and loads made relaxable (D-X.15, PJ-19): {}, {} other GOT uses left as they are", copies.relaxable, copies.unrecognised),
            format!("so: target/niji/libc.a ({} functions overridable with internal calls bound to the library, {} names weak in place), libc.so.6 ({count} versioned symbols, {native} of them native), niji-crt1.o, niji-rcrt1.o, niji-gcrt1.o, niji-grcrt1.o, niji-crti.o, niji-crtn.o, niji-Mcrt1.o, libresolv placeholder", weak.0, weak.1),
        ])
    };
    let libc_lines = if want(Group::Libc) { libc_chain()? } else { Vec::new() };

    // 5. The placeholder libraries (D-27.9, design plan/ph14/design.md §16; spec §22 notes: since
    //    2.34 libpthread is in libc.so.6): libpthread.so.0, libdl.so.2, librt.so.1, libutil.so.1,
    //    libanl.so.1 and libc_malloc_debug.so.0, generated from versions.tsv, linked against
    //    libc.so.6 and each checked against the table; empty static archives for `-l<x>`.
    let ar = std::env::var("AR").unwrap_or_else(|_| "ar".into());
    let cdebug = release_debug_cflags(root, profile);
    if want(Group::Libs) {
        let resolv_own = libresolv_object(root, &ar, profile, &release.join("libc.so.6"))?;
        println!("so: libresolv.so.2's own code: {} names in {}", resolv_own.1.len(), resolv_own.0.display());
        println!("so: {}", crate::placeholders::build(root, &release, &product.join("placeholders"), &cc, &ar, Some(&resolv_own), &cdebug)?);
    }

    //    libresolv (D-16.6, SL-SONAMES): the symbols spec Appendix C places in `libresolv.so.2`
    //    (`inet_net_pton`, `res_*`, `ns_*`, ...) are in `libc.a` like every other symbol, so the
    //    empty `libresolv.a` lets `-lresolv` resolve statically. libresolv.so.2's own code
    //    (LIBRESOLV-OWN-CODE, [`libresolv_object`]) is a separate build of those names; `libc.so.6`
    //    exports only `placeholders::STILL_FORWARDED` as `NIJI_PRIVATE` aliases, which
    //    `libresolv.so.2` (step 5) forwards to.

    for l in &libc_lines {
        println!("{l}");
    }
    phases.mark("placeholders");
    if want(Group::Libm) {
        run_libm(root, &cc, &ar, profile)?;
        phases.mark("libm");
        // libmvec.so.1 (SYS-LIBMVEC): the vector function ABI exports of versions.tsv, each lane libm's
        // scalar function, so it is linked after libm.so.6; libmvec.a and the libmvec.so link.
        println!("so: {}", crate::libmvec::build(root, &release, &product.join("libmvec"), &cc, &ar, &cdebug)?);
        phases.mark("libmvec");
    }
    drop(early);
    phases.mark("early-builds-wait");
    if want(Group::Ld) {
        run_ld(root, &cc, profile, layout)?;
        phases.mark("ld");
        if layout == Layout::Traced && let Some(r) = relink.borrow().as_ref() {
            relayout_libc_so(root, profile, r)?;
            phases.mark("libc-dyn-layout");
        }
    }
    if want(Group::Tools) {
        run_ldconfig(root, &cc, profile)?;
        phases.mark("ldconfig");
        run_localedef(root, &cc, profile)?;
        phases.mark("localedef");
        run_getconf(root, &cc, &release, &cdebug)?;
        run_getent(root, &cc, &cdebug)?;
        run_iconv(root, &cc, &cdebug)?;
        run_ldd(root, &cc, &release, &cdebug)?;
        phases.mark("utilities");
    }
    // The data products, written beside the builds since the start ([`EarlyData`]); their lines print here, in order.
    for line in data.wait()? {
        println!("{line}");
    }
    check_placement(root, &release)?;
    phases.mark("charmaps-placement");
    // STATIC-ARCHIVE-NODEBUG: after the last link over libc.a (the utilities); a partial build that left it keeps it.
    if want(Group::Libc) {
        strip_archive_debug(&release.join("libc.a"))?;
        phases.mark("strip");
    }
    // R14-12: no shared product defines or exports a GLIBC_PRIVATE version.
    crate::placeholders::check_no_private(&release)?;
    check_products_tag(&release, &tag)?;
    crate::safe_statics::check_products(root, &release)?;
    // SYS-ABI-DT-RELR: every symbol-less node of the reference that libniji honours is defined.
    let empty = crate::empty_versions::check(root, &release)?;
    println!("so: {empty} symbol-less version nodes defined ({})", crate::empty_versions::TABLE);
    // After the last product: every layout contract of layout/contracts.tsv (D-X.48) on the products, among them
    // the 64-byte entries (D-4.33), the classed pages' XREF bias (D-X.34), the hot kernels' jumps off 32-byte
    // boundaries (D-4.67) and no build path in any product (PRODUCT-PATH-REMAP).
    // STARTUP-TEXT-WINDOWS (D-X.49) reads its budget for this profile.
    // LAYOUT-TRACE-AT-BUILD: the products name the lists they were grouped from (before the check, whose verdict
    // cache hashes the products directory and so the lists' hashes in the marker).
    let lists = trace_lists_dir(&product, profile);
    if let Some(set) = only {
        // SO-MUTANT-PRODUCTS: an ungrouped set's contracts fail anyway (the warning below); a partial set keeps the
        // full set's layout marker.
        println!("so: --products {set}: the layout contracts are not checked (an ungrouped partial set)");
    } else {
        let tmp = tmp_name(&release.join(crate::hotlists::MARKER));
        fs::write(&tmp, crate::hotlists::marker_text(&release, &lists)).map_err(|e| e.to_string())?;
        publish(&tmp, &release.join(crate::hotlists::MARKER))?;
        match crate::layout::check_products(root, &release, Some(profile.name())) {
            // The explicit opt-out (ruling #5190): an ungrouped product is correct but misses the start-up contracts.
            Err(e) if layout == Layout::Ungrouped => println!("so: WARNING: {}=ungrouped: an UNGROUPED product (no start-up layout; more start-up faults); its layout contracts fail:
{e}", crate::hotlists::TRACE_ENV),
            r => r?,
        }
        phases.mark("layout");
    }
    // D-X.164: every shipped object (each ELF file, each archive member of a product named by a `file` row of
    // tools/deb/manifest.tsv) has the SHSTK property.
    let cet = crate::cetnote::check_release(root, &release)?;
    println!("so: {cet} shipped ELF files and archives carry the SHSTK property (D-X.164, {})", crate::cetnote::SHIPPED_MANIFEST);
    // STATIC-ARCHIVE-NODEBUG: the shipped libc.a, whoever wrote it, has no debug sections.
    check_archive_nodebug(&release.join("libc.a"))?;
    // SO-MUTANT-PRODUCTS: the products this partial build left, before the marker and the manifest (which lists it).
    if let (Some(set), Some(before)) = (only, &before) {
        let left = left_from_baseline(&release, before)?;
        let list = tmp_name(&release.join(BASELINE_LIST));
        let text: String = left.iter().map(|p| format!("{p}\n")).collect();
        fs::write(&list, format!("# SO-MUTANT-PRODUCTS: built --products {set}; these products are the full build's\n{text}")).map_err(|e| e.to_string())?;
        publish(&list, &release.join(BASELINE_LIST))?;
        println!("so: --products {set}: {} product(s) left as the full build made them ({BASELINE_LIST})", left.len());
    }
    // The marker last, so a set that was not finished has none.
    let marker = tmp_name(&release.join(".profile"));
    fs::write(&marker, format!("{}
", profile.name())).map_err(|e| e.to_string())?;
    publish(&marker, &release.join(".profile"))?;
    // CI-PRODUCTS-ONCE: the manifest after the marker, so only a finished set has one.
    crate::import::write_manifest(&release, &built_from)?;
    phases.mark("manifest");
    if let Some(s) = &sets {
        if crate::so_cache::reads_in_key(root, "product cache")? {
            s.store(&release, &product, profile.name());
        }
        phases.mark("cache-store");
    }
    print_dropped(&release, &cleared);
    println!("{}", phase_line("total", run_started.elapsed()));
    Ok(match only {
        None => Made::Full,
        Some(_) => Made::Partial { ld: want(Group::Ld) },
    })
}
