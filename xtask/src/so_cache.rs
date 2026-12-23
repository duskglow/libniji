//! The product cache of `cargo xtask so` (XTASK-SO-PRODUCT-CACHE, coordinator ruling #8827, challenge #8851).
//!
//! A product build re-made every product on every run: a no-op build of the default (traced) layout took 329 s on
//! the Zen 1 build host, 274 s of it the trace-at-build of `libc.a`. Two caches, both keyed on content only (sha256 of
//! bytes, never a modification time), let a build skip work whose inputs are those of an earlier full build:
//!
//! * **The set** (`target/so-cache/sets/<key>`): every product of `target/niji` and the files later commands read
//!   from `target/product` ([`side_files`]: the start-up lists the products' marker names, the bin plan, the trace
//!   logs, the placeholder bodies), and every file of `target/niji-test` (test links that name this tree's loader
//!   and library by path, served to this tree only: the key takes the tree's root).
//!   The key ([`set_key`]) covers the tree's product inputs ([`in_key`], by
//!   [`tree_lines`]: what cargo compiles for a product, the Rust sources the compat scan reads, and the tables,
//!   headers, scripts and data `cargo xtask so` opens; no test, document or other tool, PRODUCT-CACHE-KEY-INPUTS),
//!   the headers the build staged from the host before the key is taken
//!   (the kernel UAPI copies, [`staged_lines`]), the system headers the trace's probes include ([`probe_lines`]),
//!   the xtask sources the product build runs (not the whole binary: [`crate::product_key`], D-X.1006),
//!   the tools by content and by version, the environment ([`env_lines`]) and the profile and
//!   layout. Every cargo output is a function of those (the sources, `Cargo.lock`, the toolchain and the flags), so
//!   the set key does not need them. A hit copies the set back, checks every copy against the stored sha256 and
//!   writes the manifest afresh; a set that does not verify is a miss and the build runs in full.
//! * **The trace** (`target/so-cache/traces/<key>`): the lists and log of a trace-at-build. Its key ([`trace_key`])
//!   takes the archive the trace links (`hot-text.pre-group.a`, a cargo output after the post-processing) by
//!   content instead of the Rust sources, so a change that leaves the library's archive as it was (a test, another
//!   product's crate, a document) keeps the trace; the tree lines leave out `crates/**/*.rs` only (the trace reads no
//!   Rust source: `tools/hottext/regen.sh` compiles C probes and reads `page_faults.c`).
//!
//! The input list is proven on every build that stores: a build that missed the set runs a read watcher
//! (`tools/so_reads.py`, unprivileged fanotify on every directory of the tree; beside a gate's tests the build runs
//! in its own view of the tree, `tools/so_view.py`, so the watcher sees the build's processes only), and a set
//! or trace is stored only when every tree file the build opened is in the key; otherwise the build says which files
//! and stores nothing (`NIJI_SO_READS=strict`: a build error). So no entry is ever stored from a build that read an
//! input the key does not take. A file the build looks for and does not find is not seen (an open that fails sends
//! no event): the list names the optional files it knows of (`rust-toolchain`), and a file new in a key directory
//! changes the key.
//!
//! Only a finished build is stored (the set after its manifest, the trace after a successful trace). An entry that
//! does not read back exactly (magic, key, sum of its index, every file's sha256) is a miss, never a hit. Under the CI
//! train (`NIJI_TRAIN` set, not `0`) and with `NIJI_SO_CACHE=0` ([`OFF_ENV`]) neither cache is read or written, as the
//! layout verdict cache does (the train decision: RULING NEEDED in the story's hand-back).
//!
//! Each key's text (the lines it hashes) is left in `target/so-cache/set.key` and `trace.key`: a diff of two builds'
//! texts names the input that made a miss.
use std::fs;
use std::path::{Path, PathBuf};

use crate::import::Entry;

/// The key lines `build.rs` wrote from the sources this binary was built from ([`crate::product_key`]).
/// `BUILT_MODULES` is for the tests, which check it against `product_key::MODULES`.
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) mod built {
    include!(concat!(env!("OUT_DIR"), "/product_key.rs"));
}
use crate::sha256::{sha256_files, sha256_text};

/// Where the entries live, relative to the workspace root.
pub(crate) const DIR: &str = "target/so-cache";
/// `0` turns both caches off.
pub(crate) const OFF_ENV: &str = "NIJI_SO_CACHE";
const SET_MAGIC: &str = "niji so set cache 2";
const TRACE_MAGIC: &str = "niji so trace cache 1";
/// Sets kept (about 34 MB each for the test profile), the newest by use.
const KEEP_SETS: usize = 3;
/// Traces kept (about 0.2 MB each).
const KEEP_TRACES: usize = 4;
/// Variables that change what the build makes, besides those of `layout_verdict` and the prefixed ones below.
/// Locale variables (`LANG`, `LANGUAGE`, `LC_*`) are not key inputs: product build children pin `LC_ALL=C.UTF-8`
/// and clear inherited locale overrides ([`crate::so::pin_locale`]).
const ENV_EXTRA: &[&str] = &[
    "AR", "CFLAGS", "CPPFLAGS", "LDFLAGS", "SOURCE_DATE_EPOCH", "HOTTEXT_GDB", "PYTHONPATH",
    "PYTHONHASHSEED", "TZ", "SHELL",
];
/// Every variable with one of these prefixes is a key input (`NIJI_FULL_PROFILE`, `NIJI_LAYOUT_TRACE`, the plants
/// tag, `RUSTFLAGS`, `CARGO_*`, ...).
const ENV_PREFIXES: &[&str] = &["NIJI_", "CARGO", "RUST"];
/// Tools the build runs besides the compiler driver's (which `layout_verdict::host_inputs` covers), by content.
const TOOLS_EXTRA: &[&str] = &["ar", "objcopy", "strip", "ld", "as", "nm", "readelf", "gzip", "python3", "bash", "sh", "sort", "sha256sum", "rustc", "cargo"];
/// The trace's C probes and the start-up probe, preprocessed for the system headers they include.
const PROBES_DIR: &str = "tools/hottext/probes";
const PAGE_FAULTS: &str = "crates/core/tests/oracle/page_faults.c";
/// The header `page_faults.c` includes from its own directory (its report, so a mode's traced set).
const FAULT_COUNT_H: &str = "crates/core/tests/oracle/fault_count.h";

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Mode {
    Use,
    Train,
    Off,
}

pub(crate) fn mode(env: &dyn Fn(&str) -> Option<String>) -> Mode {
    if env("NIJI_TRAIN").is_some_and(|v| !v.is_empty() && v != "0") {
        Mode::Train
    } else if env(OFF_ENV).is_some_and(|v| v == "0") {
        Mode::Off
    } else {
        Mode::Use
    }
}

/// What a key is taken from, besides the tree: the build's own process, or a test's stand-ins.
pub(crate) struct Ctx<'a> {
    pub root: &'a Path,
    /// The key lines of the xtask sources the product build runs and of the crates it links ([`built::KEY_LINES`];
    /// D-X.1006).
    pub xtask: Vec<String>,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub env_names: Vec<String>,
    /// Tools by name and resolved path (`None`: not found), hashed by content.
    pub tools: Vec<(String, Option<PathBuf>)>,
    /// Lines that need no hashing: tool versions, `rustc -vV`, the compiler's own tools and libraries.
    pub versions: Vec<String>,
    /// `<profile> <layout>`.
    pub flags: String,
    /// The C compiler that preprocesses the probes.
    pub cc: String,
}

impl<'a> Ctx<'a> {
    /// The context of this process.
    pub(crate) fn of_process(root: &'a Path, env: &'a dyn Fn(&str) -> Option<String>, flags: String) -> Result<Ctx<'a>, String> {
        Self::of_names(root, env, std::env::vars_os().filter_map(|(k, _)| k.into_string().ok()).collect(), flags)
    }

    /// The context of this process's binary and tools, with the set variables `names` (read through `env`).
    fn of_names(root: &'a Path, env: &'a dyn Fn(&str) -> Option<String>, names: Vec<String>, flags: String) -> Result<Ctx<'a>, String> {
        let xtask = built::KEY_LINES.iter().map(|l| l.to_string()).collect();
        let env_names = key_env_names(names);
        let path = env("PATH").unwrap_or_default();
        let gdb = env("HOTTEXT_GDB").unwrap_or_else(|| "gdb".into());
        let cc = env("CC").unwrap_or_else(|| "cc".into());
        let mut tools: Vec<(String, Option<PathBuf>)> = TOOLS_EXTRA.iter().map(|t| (t.to_string(), crate::layout_verdict::which(t, &path).ok())).collect();
        tools.push(("gdb".into(), crate::layout_verdict::which(&gdb, &path).ok()));
        tools.push(("cc".into(), crate::layout_verdict::which(&cc, &path).ok()));
        let mut versions = crate::layout_verdict::host_inputs(env, &env_names)?;
        versions.extend(crate::import::toolchain(root));
        Ok(Ctx { root, xtask, env, env_names, tools, versions, flags, cc })
    }
}

/// Cargo's job count.
const JOBS_ENV: &str = "CARGO_BUILD_JOBS";
/// The variables that never change what the build makes, so no key takes them although a keyed prefix
/// ([`ENV_PREFIXES`]) would: [`READS_ENV`] decides only whether a read outside the key fails the build; [`VIEW_ENV`] and
/// [`VIEW_OUTSIDE_ENV`] say the build runs in its own view of the tree, and a build in the view and one without it make
/// the same bytes; [`JOBS_ENV`] sets cargo's parallelism, and builds at 6 and 60 jobs make the same bytes (D-X.277);
/// [`crate::tracedset::BASE_ENV`] is read after the build (D-X.276).
/// So a strict build, a gate's build in its view and a plain `cargo xtask so` share their entries. Unprefixed
/// variables left out of the key are those [`ENV_EXTRA`] does not name (`LANG`, `LANGUAGE`, `LC_*`).
const NOT_KEY_ENV: &[&str] = &[READS_ENV, VIEW_ENV, VIEW_OUTSIDE_ENV, JOBS_ENV, crate::tracedset::BASE_ENV];

/// The names of the set variables a key may take: all but [`NOT_KEY_ENV`]. Every key part takes its names from here,
/// `layout_verdict::host_inputs`' `NIJI_*` lines included.
pub(crate) fn key_env_names(mut names: Vec<String>) -> Vec<String> {
    names.retain(|k| !NOT_KEY_ENV.contains(&k.as_str()));
    names
}

/// The key lines of the environment: every variable of [`ENV_EXTRA`], `layout_verdict`'s list and the
/// [`ENV_PREFIXES`] ones, set or not, of [`key_env_names`].
pub(crate) fn env_lines(env: &dyn Fn(&str) -> Option<String>, names: &[String]) -> Vec<String> {
    let names = key_env_names(names.to_vec());
    let mut keys: Vec<String> = ENV_EXTRA.iter().chain(crate::layout_verdict::ENV).map(|s| s.to_string()).chain(names.into_iter().filter(|k| ENV_PREFIXES.iter().any(|p| k.starts_with(p)))).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter().map(|k| format!("env {k}={:?}", env(&k))).collect()
}

/// The key lines of the host: the xtask sources the product build runs and every tool by content, the environment
/// and the version lines.
pub(crate) fn host_lines(ctx: &Ctx) -> Result<Vec<String>, String> {
    let mut out = ctx.xtask.clone();
    out.extend(env_lines(ctx.env, &ctx.env_names));
    for (name, p) in &ctx.tools {
        out.push(match p {
            Some(p) => format!("tool {name} {}", file_sha(p)?),
            None => format!("tool {name} absent"),
        });
    }
    out.extend(ctx.versions.iter().map(|v| format!("version {v}")));
    Ok(out)
}

/// The sha256 of one file (symbolic links followed).
pub(crate) fn file_sha(p: &Path) -> Result<String, String> {
    let c = p.canonicalize().map_err(|e| format!("{}: {e}", p.display()))?;
    sha256_files(Path::new("/"), &[c.display().to_string()])?.pop().ok_or_else(|| format!("{}: no sum", p.display()))
}

/// Whether a tree path (relative, `/`-separated) is left out of every key: the build's own output, git's data, and
/// Python's bytecode caches (`__pycache__`, which a test run leaves beside `spec/tools/*.py`): Python derives them from
/// the `.py` files, which are key inputs, and compiles the source again when a cache does not match it.
fn outside_tree(rel: &str) -> bool {
    rel == "target" || rel == "fuzz/target" || rel == ".git" || rel.rsplit('/').next() == Some("__pycache__")
}

/// The tree files outside the cargo inputs ([`crate::so::tag_covers`]) that a product build reads
/// (PRODUCT-CACHE-KEY-INPUTS, measured with the read watcher on a full fast and release build): cargo's workspace
/// files and toolchain, the trace's `page_faults.c` and its header, the layout contracts, the package manifest, and
/// the ABI tables the link steps read (prototypes, versions, the compat plan and lists, the message tables, sysconf and getconf).
const KEY_FILES: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    "rust-toolchain",
    "crates/Cargo.toml",
    "crates/Cargo.lock",
    "xtask/Cargo.toml",
    PAGE_FAULTS,
    FAULT_COUNT_H,
    "layout/contracts.tsv",
    "tools/deb/manifest.tsv",
    "spec/abi/compat-missing-libm.tsv",
    "spec/abi/compat-missing.tsv",
    "spec/abi/compat-plan.tsv",
    "spec/abi/empty-versions.tsv",
    "spec/abi/errmsgs.tsv",
    "spec/abi/getconf.tsv",
    "spec/abi/native.tsv",
    "spec/abi/prototypes.tsv",
    "spec/abi/sigmsgs.tsv",
    "spec/abi/sysconf.tsv",
    "spec/abi/versions.tsv",
];
/// The tree directories whose every file is a key input, for the same reason: cargo's configuration, the staged
/// headers' source, the compiler wrapper, the trace's scripts and probes, and the data the locales and charmaps are
/// made from (the build reads part of each; the whole directory is cheaper to keep exact than a file list).
const KEY_DIRS: &[&str] = &[".cargo", "libc-include", "scripts", "tools/hottext", "spec/cldr", "spec/encoding", "spec/locale-probe", "spec/unicode"];
/// The tree files a product build reads that are no product input: `.synced` (the commit a role was synced from,
/// for the manifest's `head` line, which a restore writes afresh).
const NOT_INPUTS: &[&str] = &[".synced"];

/// Whether the tree path `rel` is a key input: a cargo input of a product crate ([`crate::so::tag_covers`], the
/// list the build tag takes, which `check_tag_covers` proves against cargo's dep-info), the manifest of any crate of
/// the workspace (it changes cargo's resolution), a Rust source of any crate outside a `tests` directory (the compat
/// exports follow the functions the tree defines: `compat::defined_names` reads them), a [`KEY_FILES`] entry or a
/// file below a [`KEY_DIRS`] entry. The read watcher ([`Reads`]) proves the list on every build that stores.
pub(crate) fn in_key(rel: &str, crates: &std::collections::BTreeSet<String>) -> bool {
    let parts: Vec<&str> = rel.split('/').collect();
    KEY_FILES.contains(&rel)
        || KEY_DIRS.iter().any(|d| rel.strip_prefix(d).is_some_and(|r| r.starts_with('/')))
        || matches!(parts.as_slice(), ["crates", _, "Cargo.toml"])
        || (parts[0] == "crates" && rel.ends_with(".rs") && !parts[..parts.len() - 1].iter().any(|c| *c == "tests" || *c == "target"))
        || crate::so::tag_covers(Path::new(rel), crates)
}

/// The key lines of the tree under `root`: `file <path> <sha256>` for every regular file [`in_key`],
/// `link <path> <target>` for every such symbolic link (not followed), sorted by path, but [`outside_tree`] and, with
/// `skip_rust`, the `crates/**/*.rs` files. Contents only: a file whose modification time alone changed keeps its
/// line.
pub(crate) fn tree_lines(root: &Path, skip_rust: bool) -> Result<Vec<String>, String> {
    let crates = crate::so::product_crates(root);
    let mut files = Vec::new();
    let mut lines = Vec::new();
    let mut stack = vec![String::new()];
    while let Some(rel) = stack.pop() {
        let dir = if rel.is_empty() { root.to_path_buf() } else { root.join(&rel) };
        for e in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
            let name = e.file_name().to_string_lossy().into_owned();
            let path = if rel.is_empty() { name } else { format!("{rel}/{name}") };
            if outside_tree(&path) {
                continue;
            }
            let ft = e.file_type().map_err(|er| format!("{path}: {er}"))?;
            if ft.is_dir() && !ft.is_symlink() {
                stack.push(path);
                continue;
            }
            if !in_key(&path, &crates) {
                continue;
            }
            if ft.is_symlink() {
                let t = fs::read_link(e.path()).map_err(|er| format!("{path}: {er}"))?;
                lines.push(format!("link {path} {}", t.display()));
            } else if ft.is_file() {
                if !(skip_rust && path.starts_with("crates/") && path.ends_with(".rs")) {
                    files.push(path);
                }
            } else {
                lines.push(format!("other {path}"));
            }
        }
    }
    files.sort();
    for (f, h) in files.iter().zip(sha256_files(root, &files)?) {
        lines.push(format!("file {f} {h}"));
    }
    lines.sort();
    Ok(lines)
}

/// The key lines of what the build has staged in `release` before the key is taken (the headers, among them the
/// host's kernel UAPI copies).
pub(crate) fn staged_lines(release: &Path) -> Result<Vec<String>, String> {
    let entries = crate::import::hash_entries(release, owned_listing(release)?, str::to_string)?;
    Ok(entries
        .into_iter()
        .map(|e| match e {
            Entry::File { path, sha } => format!("staged {path} {sha}"),
            Entry::Link { path, target } => format!("staged-link {path} {target}"),
        })
        .collect())
}

/// The key lines of the system headers the trace's probes include: each probe preprocessed by `cc`.
pub(crate) fn probe_lines(root: &Path, cc: &str) -> Result<Vec<String>, String> {
    let mut probes: Vec<String> = match fs::read_dir(root.join(PROBES_DIR)) {
        Ok(rd) => rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".c")).map(|n| format!("{PROBES_DIR}/{n}")).collect(),
        Err(_) => Vec::new(),
    };
    probes.sort();
    if root.join(PAGE_FAULTS).is_file() {
        probes.push(PAGE_FAULTS.to_string());
    }
    let mut out = Vec::new();
    for p in probes {
        let o = crate::so::command(cc)
            .args(["-E", "-std=gnu17", "-O2"])
            .arg(root.join(&p))
            .current_dir(root)
            .output()
            .map_err(|e| format!("{cc} -E {p}: {e}"))?;
        let body = if o.status.success() { sha256_text(&String::from_utf8_lossy(&o.stdout))? } else { "does-not-preprocess".into() };
        out.push(format!("probe {p} {body}"));
    }
    Ok(out)
}

/// Whether a products path is the product build's own: not below another command's entry (`so::OTHER_COMMANDS`).
fn owned(path: &str) -> bool {
    !crate::so::OTHER_COMMANDS.contains(&path.split('/').next().unwrap_or(""))
}

/// The listing of `release` without the entries of other commands.
fn owned_listing(release: &Path) -> Result<Vec<Entry>, String> {
    Ok(crate::import::listing(release)?.into_iter().filter(|e| owned(e.path())).collect())
}

/// The key of `parts`; the text it hashes is left in `<root>/target/so-cache/<kind>.key` (best effort), so a miss
/// can be explained by a diff of two builds' texts.
fn key_of(root: &Path, kind: &str, magic: &str, parts: &[(&str, &[String])]) -> Result<String, String> {
    let t = key_text(magic, parts);
    leave_text(root, kind, &t);
    sha256_text(&t)
}

/// Leaves a key's text in `<root>/target/so-cache/<kind>.key` (best effort).
fn leave_text(root: &Path, kind: &str, t: &str) {
    let dir = root.join(DIR);
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(dir.join(format!("{kind}.key")), t);
    }
}

/// The text a key hashes.
fn key_text(magic: &str, parts: &[(&str, &[String])]) -> String {
    let mut t = format!("{magic}\n");
    for (class, lines) in parts {
        for l in *lines {
            t.push_str(class);
            t.push(' ');
            t.push_str(l);
            t.push('\n');
        }
    }
    t
}

/// The set's key: the profile and layout, the tree's root, the host, the whole tree, the staged headers and the
/// probes' system headers.
#[cfg(test)]
pub(crate) fn set_key(ctx: &Ctx, release: &Path) -> Result<String, String> {
    let t = set_text(ctx, release)?;
    leave_text(ctx.root, "set", &t);
    sha256_text(&t)
}

/// The text [`set_key`] hashes.
fn set_text(ctx: &Ctx, release: &Path) -> Result<String, String> {
    let flags = vec![ctx.flags.clone(), format!("root {}", ctx.root.canonicalize().map_err(|e| e.to_string())?.display())];
    let (host, tree, staged, probes) = (host_lines(ctx)?, tree_lines(ctx.root, false)?, staged_lines(release)?, probe_lines(ctx.root, &ctx.cc)?);
    Ok(key_text(SET_MAGIC, &[("flags", &flags), ("host", &host), ("tree", &tree), ("staged", &staged), ("probes", &probes)]))
}

/// PRECHECK-WASTE-CHECKS: whether the cache holds a readable set for `ctx` with the headers staged in `release` (a
/// scratch directory holding only them): then `cargo xtask so` restores the products instead of building them. The
/// key is taken as [`set_key`] takes it, but its text is not written (`set.key` stays the last build's).
pub(crate) fn set_present(ctx: &Ctx, release: &Path) -> Result<bool, String> {
    if mode(ctx.env) != Mode::Use {
        return Err(format!("the product cache is off here (NIJI_TRAIN or {OFF_ENV}=0)"));
    }
    let key = sha256_text(&set_text(ctx, release)?)?;
    Ok(matches!(read_index(&ctx.root.join(DIR).join("sets").join(&key), SET_MAGIC, &key), Ok(Some(_))))
}

/// The trace's key: the profile, the tree's root, the host, the archive it links by content, the tree but its
/// Rust sources, and the probes' system headers.
pub(crate) fn trace_key(ctx: &Ctx, archive: &Path) -> Result<String, String> {
    let flags = vec![ctx.flags.clone(), format!("root {}", ctx.root.canonicalize().map_err(|e| e.to_string())?.display())];
    let cargo = vec![format!("pre-group-archive {}", file_sha(archive)?)];
    let (host, tree, probes) = (host_lines(ctx)?, tree_lines(ctx.root, true)?, probe_lines(ctx.root, &ctx.cc)?);
    key_of(ctx.root, "trace", TRACE_MAGIC, &[("flags", &flags), ("host", &host), ("cargo", &cargo), ("tree", &tree), ("probes", &probes)])
}

/// The files of `product` (`target/product`) a later command reads: every regular file directly in the profile's
/// directory but the archives, dep-info (`*.a`, `*.d`) and the traced-set id (written after every build), and every
/// regular file below the profile's `libc-so/` and below `placeholders/`. Relative, sorted.
pub(crate) fn side_files(product: &Path, profile: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(product.join(profile)) {
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if e.file_type().is_ok_and(|t| t.is_file()) && !n.ends_with(".a") && !n.ends_with(".d") && n != crate::tracedset::ID_FILE {
                out.push(format!("{profile}/{n}"));
            }
        }
    }
    // libc.so.6's lists, read after the build like the profile's own.
    let mut stack = vec!["placeholders".to_string(), format!("{profile}/{}", crate::hottext::SO_LISTS)];
    while let Some(rel) = stack.pop() {
        let Ok(rd) = fs::read_dir(product.join(&rel)) else { continue };
        for e in rd.flatten() {
            let p = format!("{rel}/{}", e.file_name().to_string_lossy());
            match e.file_type() {
                Ok(t) if t.is_dir() => stack.push(p),
                Ok(t) if t.is_file() => out.push(p),
                _ => {}
            }
        }
    }
    out.sort();
    out
}

/// The regular files directly in `test` (`target/niji-test`), sorted.
fn test_files(test: &Path) -> Vec<String> {
    let mut out: Vec<String> = fs::read_dir(test).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// An entry's index: magic, key, one line per record, and the sha256 of all that.
fn index_text(magic: &str, key: &str, records: &[String]) -> Result<String, String> {
    let mut t = format!("{magic}\nkey {key}\n");
    for r in records {
        if r.contains('\n') {
            return Err("a record holds a newline".into());
        }
        t.push_str(r);
        t.push('\n');
    }
    let sum = sha256_text(&t)?;
    Ok(format!("{t}sum {sum}\n"))
}

/// The records of the index at `dir/index` for `key`: `Ok(None)` when there is none, `Err` when it does not read
/// back exactly.
fn read_index(dir: &Path, magic: &str, key: &str) -> Result<Option<Vec<String>>, String> {
    let text = match fs::read(dir.join("index")) {
        Ok(b) => String::from_utf8(b).map_err(|_| "index not UTF-8".to_string())?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    let body = text.strip_suffix('\n').ok_or("index: no final newline")?;
    let (head, sum_line) = body.rsplit_once('\n').ok_or("index too short")?;
    if sum_line.strip_prefix("sum ") != Some(sha256_text(&format!("{head}\n"))?.as_str()) {
        return Err("index: the sum does not match the text".into());
    }
    let mut lines = head.lines();
    if lines.next() != Some(magic) {
        return Err("index: not an entry of this cache".into());
    }
    if lines.next().and_then(|l| l.strip_prefix("key ")) != Some(key) {
        return Err("index: the entry is for another key".into());
    }
    Ok(Some(lines.map(str::to_string).collect()))
}

fn copy_into(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(d) = dst.parent() {
        fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    fs::copy(src, dst).map(|_| ()).map_err(|e| format!("copy {} to {}: {e}", src.display(), dst.display()))
}

/// The use count of the newest entry under `kind_dir`, plus one (the order kept by [`evict`]; never a time).
fn next_stamp(kind_dir: &Path) -> u64 {
    let Ok(rd) = fs::read_dir(kind_dir) else { return 1 };
    rd.flatten().filter_map(|e| fs::read_to_string(e.path().join("stamp")).ok()).filter_map(|s| s.trim().parse::<u64>().ok()).max().unwrap_or(0) + 1
}

fn stamp(entry: &Path, kind_dir: &Path) {
    let n = next_stamp(kind_dir);
    let _ = fs::write(entry.join("stamp"), format!("{n}\n"));
}

/// Keeps the `keep` entries of `kind_dir` used last, and removes left-over temporary directories.
fn evict(kind_dir: &Path, keep: usize) {
    let Ok(rd) = fs::read_dir(kind_dir) else { return };
    let mut entries: Vec<(u64, PathBuf)> = Vec::new();
    for e in rd.flatten() {
        let p = e.path();
        if e.file_name().to_string_lossy().starts_with(".tmp-") {
            let _ = fs::remove_dir_all(&p);
            continue;
        }
        let n = fs::read_to_string(p.join("stamp")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0);
        entries.push((n, p));
    }
    entries.sort();
    let extra = entries.len().saturating_sub(keep);
    for (_, p) in entries.into_iter().take(extra) {
        let _ = fs::remove_dir_all(p);
    }
}

/// Writes an entry: the files (`rel` under `from` -> `files/<tag>/<rel>`), its index, then moves it into place.
fn write_entry(kind_dir: &Path, key: &str, magic: &str, records: &[String], files: &[(&str, &Path, String)]) -> Result<(), String> {
    fs::create_dir_all(kind_dir).map_err(|e| format!("{}: {e}", kind_dir.display()))?;
    let tmp = kind_dir.join(format!(".tmp-{}-{key}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    for (tag, from, rel) in files {
        copy_into(&from.join(rel), &tmp.join("files").join(tag).join(rel))?;
    }
    fs::write(tmp.join("index"), index_text(magic, key, records)?).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let dst = kind_dir.join(key);
    let _ = fs::remove_dir_all(&dst);
    fs::rename(&tmp, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
    stamp(&dst, kind_dir);
    Ok(())
}

/// The key text kept in each stored set entry, so a later miss can name what changed ([`key_change`]).
const KEY_TEXT: &str = "key.txt";

/// What differs between the key text `old` of a stored entry and this build's `new`: per class (the first word of a
/// line), how many lines only one side has, with the first such line of each side less its last word (the sum), or
/// for an environment line its name (`env LANG`: the value may hold spaces). Empty when the texts match.
pub(crate) fn key_change(old: &str, new: &str) -> String {
    use std::collections::{BTreeMap, BTreeSet};
    let (o, n): (BTreeSet<&str>, BTreeSet<&str>) = (old.lines().collect(), new.lines().collect());
    let mut by: BTreeMap<&str, (usize, Option<&str>, Option<&str>)> = BTreeMap::new();
    for (l, gone) in o.difference(&n).map(|l| (*l, true)).chain(n.difference(&o).map(|l| (*l, false))) {
        let (class, rest) = l.split_once(' ').unwrap_or((l, ""));
        let what = match rest.split_once('=') {
            Some((name, _)) if name.starts_with("env ") => name,
            _ => rest.rsplit_once(' ').map_or(rest, |(id, _)| id),
        };
        let e = by.entry(class).or_default();
        e.0 += 1;
        let slot = if gone { &mut e.1 } else { &mut e.2 };
        slot.get_or_insert(what);
    }
    by.iter()
        .map(|(c, (k, was, now))| {
            format!("{c} {k} line(s) (stored {}, now {})", was.unwrap_or("-"), now.unwrap_or("-"))
        })
        .collect::<Vec<_>>()
        .join("; ")
}

/// The set cache of one build.
pub(crate) struct Sets {
    dir: PathBuf,
    key: String,
    text: String,
    /// The tree's `target/niji-test`.
    test: PathBuf,
}

impl Sets {
    /// The set entry for this build's key (`None`, with the reason printed, when the cache is off or the key cannot
    /// be taken: the build then runs in full and stores nothing).
    pub(crate) fn open(cache_root: &Path, ctx: &Ctx, release: &Path) -> Option<Sets> {
        match mode(ctx.env) {
            Mode::Train => {
                println!("so: product cache off: NIJI_TRAIN is set (the cache serves local builds only)");
                None
            }
            Mode::Off => {
                println!("so: product cache off: {OFF_ENV}=0");
                None
            }
            Mode::Use => match set_text(ctx, release).and_then(|t| Ok((sha256_text(&t)?, t))) {
                Ok((key, text)) => {
                    leave_text(ctx.root, "set", &text);
                    Some(Sets { dir: cache_root.join(DIR).join("sets"), key, text, test: ctx.root.join(crate::so::TEST_DIR) })
                }
                Err(e) => {
                    println!("so: product cache not usable ({e}): every product built");
                    None
                }
            },
        }
    }

    /// Restores the stored set into `release` (holding only what the build staged so far), its side files into
    /// `product` and its test links into `target/niji-test`, each copy checked against its stored sha256, the
    /// profile marker last. `Ok(true)`: restored. On a
    /// miss or an entry that does not verify, `Ok(false)` (the reason printed; `release` may hold partial copies but
    /// no profile marker: the caller clears it).
    pub(crate) fn restore(&self, release: &Path, product: &Path, profile: &str) -> Result<bool, String> {
        let entry = self.dir.join(&self.key);
        let records = match read_index(&entry, SET_MAGIC, &self.key) {
            Ok(Some(r)) => r,
            Ok(None) => {
                println!("so: product cache miss {}: every product built{}", self.key, self.against_newest());
                return Ok(false);
            }
            Err(e) => {
                println!("so: product cache entry {} is not usable ({e}): a miss, every product built", entry.display());
                return Ok(false);
            }
        };
        match restore_records(&entry, &records, release, product, Some(&self.test), profile) {
            Ok(n) => {
                stamp(&entry, &self.dir);
                println!("so: product cache hit {}: the tree, the staged headers, the tools, the product-build xtask sources, the environment, the profile and the layout are those of a full build; {n} products restored and checked by sha256 ({OFF_ENV}=0 builds them)", self.key);
                Ok(true)
            }
            Err(e) => {
                let _ = fs::remove_file(release.join(".profile"));
                println!("so: product cache entry {} does not verify ({e}): a miss, every product built", entry.display());
                Ok(false)
            }
        }
    }

    /// On a miss, `; against the newest stored entry <key>: <`key_change`>`, or nothing when no entry kept its text.
    fn against_newest(&self) -> String {
        let stamp_of = |p: &Path| {
            fs::read_to_string(p.join("stamp")).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0)
        };
        let newest = fs::read_dir(&self.dir).into_iter().flatten().flatten().map(|e| e.path())
            .filter(|p| p.join(KEY_TEXT).is_file())
            .max_by_key(|p| stamp_of(p));
        let Some(p) = newest else { return String::new() };
        let Ok(old) = fs::read_to_string(p.join(KEY_TEXT)) else { return String::new() };
        let id = p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        format!("; against the newest stored entry {id}: {}", key_change(&old, &self.text))
    }

    /// Stores the finished set (its manifest written): the products as the manifest lists them, the side files and
    /// the test links. A failure is printed, never a build error.
    pub(crate) fn store(&self, release: &Path, product: &Path, profile: &str) {
        let r = store_set(&self.dir, &self.key, release, product, Some(&self.test), profile).inspect(|_| {
            let _ = fs::write(self.dir.join(&self.key).join(KEY_TEXT), &self.text);
            evict(&self.dir, KEEP_SETS)
        });
        match r {
            Ok(n) => println!("so: product cache stored {} ({n} products)", self.key),
            Err(e) => println!("so: product cache: could not store {} ({e}); the build is complete", self.key),
        }
    }
}

/// Writes the finished set of `release` (its manifest written), its side files below `product` and, with `test`,
/// the files of that directory ([`test_files`]) as the entry `kind_dir/key`; the number of products.
fn store_set(kind_dir: &Path, key: &str, release: &Path, product: &Path, test: Option<&Path>, profile: &str) -> Result<usize, String> {
    let text = fs::read_to_string(release.join(crate::import::MANIFEST)).map_err(|e| format!("manifest: {e}"))?;
    let (_, entries) = crate::import::parse_manifest(&text)?;
    let side = side_files(product, profile);
    let side_sums = sha256_files(product, &side)?;
    let mut records = Vec::new();
    let mut files: Vec<(&str, &Path, String)> = Vec::new();
    for e in entries.iter().filter(|e| owned(e.path())) {
        match e {
            Entry::File { path, sha } => {
                records.push(format!("product file {sha} {path}"));
                files.push(("products", release, path.clone()));
            }
            Entry::Link { path, target } => records.push(format!("product link {target} {path}")),
        }
    }
    for (p, h) in side.iter().zip(&side_sums) {
        records.push(format!("side file {h} {p}"));
        files.push(("side", product, p.clone()));
    }
    if let Some(dir) = test {
        let names = test_files(dir);
        for (p, h) in names.iter().zip(sha256_files(dir, &names)?) {
            records.push(format!("test file {h} {p}"));
            files.push(("test", dir, p.clone()));
        }
    }
    write_entry(kind_dir, key, SET_MAGIC, &records, &files)?;
    Ok(entries.len())
}

/// PLANTS-ONE-BASELINE: the manifest kept beside a run snapshot's entry.
const SNAPSHOT_MANIFEST: &str = "manifest";

/// PLANTS-ONE-BASELINE: keeps the finished product set of the tree `root` (`target/niji` with its manifest, and the side
/// files of `target/product`, [`side_files`] of `profile`) as the entry `dir/name`, for [`restore_snapshot`] into
/// another tree that is a content copy of this one built with the same build tag, environment and layout. The entry is
/// the product cache's (each file with its sha256, the index summed); it is not keyed: the caller vouches that the
/// trees match. The number of products.
pub(crate) fn snapshot(dir: &Path, name: &str, root: &Path, profile: &str) -> Result<usize, String> {
    let release = root.join("target/niji");
    // No test links: they name the tree they were built in, and the snapshot serves another.
    let n = store_set(dir, name, &release, &root.join("target/product"), None, profile)?;
    let manifest = release.join(crate::import::MANIFEST);
    fs::copy(&manifest, dir.join(name).join(SNAPSHOT_MANIFEST)).map_err(|e| format!("copy {}: {e}", manifest.display()))?;
    Ok(n)
}

/// PLANTS-ONE-BASELINE: puts the entry `dir/name` of [`snapshot`] into the tree `root`, whose `target/niji` holds no
/// product (a pruned warm copy or a new copy). Every file is checked against its stored sha256 and the products
/// directory must then hold exactly the listed products ([`restore_records`]); the manifest is written from the
/// restored files with the stored header and must equal the stored manifest byte for byte. On an error the set is
/// left unfinished (no profile marker, no manifest), so a product build there starts afresh.
pub(crate) fn restore_snapshot(dir: &Path, name: &str, root: &Path) -> Result<usize, String> {
    let (entry, release) = (dir.join(name), root.join("target/niji"));
    let r = (|| -> Result<usize, String> {
        let want = fs::read_to_string(entry.join(SNAPSHOT_MANIFEST)).map_err(|e| format!("manifest: {e}"))?;
        let (header, _) = crate::import::parse_manifest(&want)?;
        let records = read_index(&entry, SET_MAGIC, name)?.ok_or_else(|| format!("{}: no entry", entry.display()))?;
        let profile = header.profile.split(' ').next().unwrap_or_default();
        let n = restore_records(&entry, &records, &release, &root.join("target/product"), None, profile)?;
        crate::import::write_manifest(&release, &header)?;
        let got = fs::read_to_string(release.join(crate::import::MANIFEST)).map_err(|e| format!("manifest: {e}"))?;
        if got != want {
            return Err("the restored set's manifest differs from the kept one".into());
        }
        Ok(n)
    })();
    if r.is_err() {
        let _ = fs::remove_file(release.join(".profile"));
        crate::import::remove_manifest(&release);
    }
    r
}

/// Copies an entry's records into place and checks every copy; the number of products.
fn restore_records(entry: &Path, records: &[String], release: &Path, product: &Path, test: Option<&Path>, profile: &str) -> Result<usize, String> {
    let mut want: Vec<Entry> = Vec::new();
    let mut side: Vec<(String, String)> = Vec::new();
    let mut tests: Vec<(String, String)> = Vec::new();
    for r in records {
        let f: Vec<&str> = r.splitn(4, ' ').collect();
        match f.as_slice() {
            ["product", "file", sha, path] => want.push(Entry::File { path: (*path).to_string(), sha: (*sha).to_string() }),
            ["product", "link", target, path] => want.push(Entry::Link { path: (*path).to_string(), target: (*target).to_string() }),
            ["side", "file", sha, path] => side.push(((*path).to_string(), (*sha).to_string())),
            ["test", "file", sha, path] if test.is_some() => tests.push(((*path).to_string(), (*sha).to_string())),
            _ => return Err(format!("unreadable record {r:?}")),
        }
    }
    let unsafe_path = |p: &str| p.is_empty() || p.starts_with('/') || p.split('/').any(|c| c == ".." || c.is_empty());
    if let Some(p) = want.iter().map(Entry::path).find(|p| !owned(p)) {
        return Err(format!("record path {p:?} is another command's"));
    }
    if let Some(p) = want.iter().map(Entry::path).chain(side.iter().map(|(p, _)| p.as_str())).find(|p| unsafe_path(p)) {
        return Err(format!("record path {p:?} leaves its directory"));
    }
    // The profile marker last, so a set that did not verify has none.
    want.sort_by_key(|e| e.path() == ".profile");
    for e in &want {
        let dst = release.join(e.path());
        match e {
            Entry::File { path, .. } if path != ".profile" => copy_into(&entry.join("files/products").join(path), &dst)?,
            Entry::File { .. } => {}
            Entry::Link { target, .. } => {
                if dst.symlink_metadata().is_ok() {
                    fs::remove_file(&dst).map_err(|e| format!("{}: {e}", dst.display()))?;
                }
                if let Some(d) = dst.parent() {
                    fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
                }
                std::os::unix::fs::symlink(target, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            }
        }
    }
    // The side files become the entry's exactly: one an earlier build left and the entry lacks would be read as this
    // set's.
    for p in side_files(product, profile).into_iter().filter(|p| !side.iter().any(|(s, _)| s == p)) {
        fs::remove_file(product.join(&p)).map_err(|e| format!("{p}: {e}"))?;
    }
    for (p, _) in &side {
        copy_into(&entry.join("files/side").join(p), &product.join(p))?;
    }
    let mut found = crate::import::hash_entries(release, owned_listing(release)?, str::to_string)?;
    let has_marker = want.iter().any(|e| e.path() == ".profile");
    if has_marker {
        // Checked before it is put in place: the copy beside the set.
        let marker = entry.join("files/products/.profile");
        found.push(Entry::File { path: ".profile".into(), sha: file_sha(&marker)? });
        found.sort();
    }
    let mut sorted = want.clone();
    sorted.sort();
    let errs = crate::import::entry_errors(&sorted, &found);
    if !errs.is_empty() {
        return Err(errs.into_iter().take(3).collect::<Vec<_>>().join("; "));
    }
    let side_rel: Vec<String> = side.iter().map(|(p, _)| p.clone()).collect();
    for ((p, want), got) in side.iter().zip(sha256_files(product, &side_rel)?) {
        if *want != got {
            return Err(format!("side file {p}: stored {want}, copied {got}"));
        }
    }
    if let Some(dir) = test {
        restore_tests(entry, dir, &tests)?;
    }
    if has_marker {
        let tmp = crate::so::tmp_name(&release.join(".profile"));
        copy_into(&entry.join("files/products/.profile"), &tmp)?;
        let marker_sha = want.iter().find_map(|e| if let Entry::File { path, sha } = e { (path == ".profile").then(|| sha.clone()) } else { None });
        if Some(file_sha(&tmp)?) != marker_sha {
            let _ = fs::remove_file(&tmp);
            return Err("the profile marker's copy does not match".into());
        }
        crate::so::publish_verbatim(&tmp, &release.join(".profile"))?;
    }
    Ok(want.len())
}

/// Makes `dir` (`target/niji-test`) hold exactly the entry's test links `tests` (name, sha256), each copy checked:
/// a link an earlier build left would run on another build's library.
fn restore_tests(entry: &Path, dir: &Path, tests: &[(String, String)]) -> Result<(), String> {
    if let Some((p, _)) = tests.iter().find(|(p, _)| p.is_empty() || p == "." || p == ".." || p.contains('/')) {
        return Err(format!("test record path {p:?} leaves its directory"));
    }
    for p in test_files(dir).into_iter().filter(|p| !tests.iter().any(|(s, _)| s == p)) {
        fs::remove_file(dir.join(&p)).map_err(|e| format!("{p}: {e}"))?;
    }
    for (p, _) in tests {
        copy_into(&entry.join("files/test").join(p), &dir.join(p))?;
    }
    let rel: Vec<String> = tests.iter().map(|(p, _)| p.clone()).collect();
    for ((p, want), got) in tests.iter().zip(sha256_files(dir, &rel)?) {
        if *want != got {
            return Err(format!("test file {p}: stored {want}, copied {got}"));
        }
    }
    Ok(())
}

/// The trace cache: `Ok(Some(lines))` when the stored trace for `key` was put into `lists` (its lists and log, each
/// checked by sha256), `Ok(None)` on a miss (the reason printed).
pub(crate) fn trace_restore(cache_root: &Path, key: &str, lists: &Path) -> Result<Option<Vec<String>>, String> {
    let entry = cache_root.join(DIR).join("traces").join(key);
    let records = match read_index(&entry, TRACE_MAGIC, key) {
        Ok(Some(r)) => r,
        Ok(None) => {
            println!("so: trace cache miss {key}: tracing");
            return Ok(None);
        }
        Err(e) => {
            println!("so: trace cache entry {} is not usable ({e}): a miss, tracing", entry.display());
            return Ok(None);
        }
    };
    let (mut files, mut lines) = (Vec::new(), Vec::new());
    for r in &records {
        if let Some(l) = r.strip_prefix("line ") {
            lines.push(l.to_string());
        } else if let Some(rest) = r.strip_prefix("file ") {
            let (sha, name) = rest.split_once(' ').ok_or_else(|| format!("unreadable record {r:?}"))?;
            if name.contains('/') || name.is_empty() || name == ".." {
                return Err(format!("trace cache entry {}: record path {name:?} leaves its directory", entry.display()));
            }
            files.push((name.to_string(), sha.to_string()));
        } else {
            println!("so: trace cache entry {} has an unreadable record: a miss, tracing", entry.display());
            return Ok(None);
        }
    }
    for (name, _) in &files {
        copy_into(&entry.join("files/lists").join(name), &lists.join(name))?;
    }
    let names: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    for ((name, want), got) in files.iter().zip(sha256_files(lists, &names)?) {
        if *want != got {
            // The lists are rewritten by the full trace that follows.
            println!("so: trace cache entry {} does not verify ({name}: stored {want}, copied {got}): a miss, tracing", entry.display());
            return Ok(None);
        }
    }
    stamp(&entry, &entry.parent().map(Path::to_path_buf).unwrap_or_default());
    println!("so: trace cache hit {key}: the archive traced, the tree but its Rust sources, the tools, the product-build xtask sources, the environment and the profile are those of a full trace; {} lists restored and checked by sha256 ({OFF_ENV}=0 traces)", files.len());
    Ok(Some(lines))
}

/// Stores a finished trace: `names` in `lists` and the lines it printed. A failure is printed, never a build error.
pub(crate) fn trace_store(cache_root: &Path, key: &str, lists: &Path, names: &[String], lines: &[String]) {
    let kind = cache_root.join(DIR).join("traces");
    let r = (|| -> Result<(), String> {
        let present: Vec<String> = names.iter().filter(|n| lists.join(n).is_file()).cloned().collect();
        let mut records: Vec<String> = present.iter().zip(sha256_files(lists, &present)?).map(|(n, h)| format!("file {h} {n}")).collect();
        records.extend(lines.iter().map(|l| format!("line {l}")));
        let files: Vec<(&str, &Path, String)> = present.iter().map(|n| ("lists", lists, n.clone())).collect();
        write_entry(&kind, key, TRACE_MAGIC, &records, &files)?;
        evict(&kind, KEEP_TRACES);
        Ok(())
    })();
    match r {
        Ok(()) => println!("so: trace cache stored {key}"),
        Err(e) => println!("so: trace cache: could not store {key} ({e}); the trace is complete"),
    }
}

/// The read watcher (`tools/so_reads.py`, an unprivileged fanotify listener on every directory of the tree).
pub(crate) const READS_SCRIPT: &str = "tools/so_reads.py";
/// The build's own view of the tree (`tools/so_view.py`), which sets [`VIEW_ENV`] in it.
pub(crate) const VIEW_SCRIPT: &str = "tools/so_view.py";
pub(crate) const VIEW_ENV: &str = "NIJI_SO_VIEW";
/// The view's socket for scripts run outside it (`tools/hottext/outside.py`), set with [`VIEW_ENV`].
pub(crate) const VIEW_OUTSIDE_ENV: &str = "NIJI_SO_VIEW_OUTSIDE";
/// `strict` makes a read outside the key a build error (the proof job and the plants); otherwise such a build
/// stores nothing and says why.
pub(crate) const READS_ENV: &str = "NIJI_SO_READS";

/// The read watcher of one build: every tree file any process opened since [`Reads::start`].
pub(crate) struct Reads {
    child: std::process::Child,
    ask: std::process::ChildStdin,
    ctl: std::io::BufReader<std::process::ChildStdout>,
    file: PathBuf,
    n: u32,
}

impl Reads {
    /// Starts the watcher on `root` and returns once its marks are in place.
    pub(crate) fn start(root: &Path) -> Result<Reads, String> {
        Reads::start_on(root, root, &root.join(DIR).join("reads"))
    }

    /// SO-MUTANT-PRODUCTS: the watcher of `root`'s tree on the directory `watched` (its paths relative to that),
    /// with its files in `dir` (made anew).
    pub(crate) fn start_on(root: &Path, watched: &Path, dir: &Path) -> Result<Reads, String> {
        use std::io::BufRead;
        let dir = dir.to_path_buf();
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let file = dir.join("reads");
        let mut child = std::process::Command::new("python3")
            .arg("-I")
            .arg(root.join(READS_SCRIPT))
            .arg(watched)
            .arg(&file)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .map_err(|e| format!("python3 {READS_SCRIPT}: {e}"))?;
        let ask = child.stdin.take().ok_or("the watcher's input")?;
        let mut ctl = std::io::BufReader::new(child.stdout.take().ok_or("the watcher's output")?);
        let mut line = String::new();
        let _ = ctl.read_line(&mut line);
        if line.trim_end() != "ready" {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("{READS_SCRIPT}: {}", if line.is_empty() { "ended before its marks were in place" } else { line.trim_end() }));
        }
        Ok(Reads { child, ask, ctl, file, n: 0 })
    }

    /// The tree paths opened so far (`?<name>` for an open the watcher could not place), every open before this
    /// call included: the watcher answers once it has read its own marker open, made after this request, and the
    /// kernel reports events in order.
    pub(crate) fn so_far(&mut self) -> Result<Vec<String>, String> {
        use std::io::{BufRead, Write};
        self.n += 1;
        let name = format!("sync-{}", self.n);
        writeln!(self.ask, "sync {name}").and_then(|()| self.ask.flush()).map_err(|e| format!("{READS_SCRIPT}: {e}"))?;
        let want = format!("sync {name}");
        loop {
            let mut line = String::new();
            if self.ctl.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err(format!("{READS_SCRIPT} ended"));
            }
            if line.trim_end() == want {
                break;
            }
        }
        parse_reads(&fs::read_to_string(&self.file).map_err(|e| format!("{}: {e}", self.file.display()))?)
    }
}

impl Drop for Reads {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The paths of a reads file; `Err` when the kernel dropped events (the record is incomplete).
fn parse_reads(text: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for l in text.lines() {
        if l == "overflow" {
            return Err("the kernel dropped open events (fanotify queue overflow): the record is incomplete".into());
        } else if let Some(p) = l.strip_prefix("read ") {
            out.push(p.to_string());
        } else if let Some(n) = l.strip_prefix("unknown ") {
            out.push(format!("?{n}"));
        }
    }
    Ok(out)
}

/// The reads of `reads` that are no key input ([`in_key`], [`NOT_INPUTS`]), sorted.
pub(crate) fn outside_key(reads: &[String], crates: &std::collections::BTreeSet<String>) -> Vec<String> {
    let mut out: Vec<String> = reads.iter().filter(|p| !NOT_INPUTS.contains(&p.as_str()) && (p.starts_with('?') || !in_key(p, crates))).cloned().collect();
    out.sort();
    out.dedup();
    out
}

static READS: std::sync::Mutex<Option<Reads>> = std::sync::Mutex::new(None);

/// Starts this process's read watcher (a build that missed the set cache); a watcher that cannot start is printed,
/// and the build then stores nothing.
pub(crate) fn watch_reads(root: &Path) {
    let mut g = READS.lock().unwrap_or_else(|e| e.into_inner());
    *g = None;
    match Reads::start(root) {
        Ok(r) => {
            let seen = if std::env::var_os(VIEW_ENV).is_some() {
                "this build's own view of the tree (its processes only)"
            } else {
                "the tree (every process)"
            };
            println!("so: product cache: read watcher on {seen}");
            *g = Some(r)
        }
        Err(e) => println!("so: product cache: no read watcher ({e}): this build stores no set and no trace"),
    }
}

/// The [`READS_ENV`] value the agent gate's products step sets ([`refusal_fails`]).
pub(crate) const READS_KEY: &str = "key";

/// Whether a refused store fails the build: always under `strict`; under [`READS_KEY`] only a read outside the key
/// seen in the build's own view of the tree, where every open is the build's (D-X.191). A missing watcher, dropped
/// events, or a read seen without the view (any process's) only stores nothing.
pub(crate) fn refusal_fails(mode: &str, in_view: bool, outside: bool) -> bool {
    match mode {
        "strict" => true,
        READS_KEY => in_view && outside,
        _ => false,
    }
}

/// Whether this build may store an entry of `what`:its watcher runs and every tree file opened so far is a key
/// input. Otherwise the reason is printed and the answer is no; under `NIJI_SO_READS=strict` a read outside the key
/// (or no watcher) is an error.
pub(crate) fn reads_in_key(root: &Path, what: &str) -> Result<bool, String> {
    let mode = std::env::var(READS_ENV).unwrap_or_default();
    let mut g = READS.lock().unwrap_or_else(|e| e.into_inner());
    let (why, outside) = match g.as_mut().map(Reads::so_far) {
        None => ("no read watcher ran".to_string(), false),
        Some(Err(e)) => (e, false),
        Some(Ok(reads)) => {
            let out = outside_key(&reads, &crate::so::product_crates(root));
            if out.is_empty() {
                return Ok(true);
            }
            let n = out.len();
            let files = out.join(", ");
            let why = format!("the build read {n} tree file(s) outside the product cache key: {files}");
            (format!("{why} (add them to in_key in xtask/src/so_cache.rs)"), true)
        }
    };
    if refusal_fails(&mode, std::env::var_os(VIEW_ENV).is_some(), outside) {
        return Err(format!("so: {what}: {why} ({READS_ENV}={mode})"));
    }
    println!("so: {what}: not stored: {why}");
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tree, its products and stand-ins for the xtask binary and a tool, in a fresh directory.
    struct Fx {
        root: PathBuf,
        release: PathBuf,
        product: PathBuf,
        key_lines: PathBuf,
        tool: PathBuf,
        outside: PathBuf,
    }

    fn put(p: &Path, text: &str) {
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn fx(tag: &str) -> Fx {
        let d = std::env::temp_dir().join(format!("xtask-so-cache-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let root = d.join("tree");
        put(&root.join("spec/abi/versions.tsv"), "name\tversion\n");
        put(&root.join("crates/c/src/lib.rs"), "pub fn f() {}\n");
        put(&root.join("crates/c/data.tsv"), "row\n");
        put(&root.join("target/junk"), "build output\n");
        let release = root.join("target/niji");
        put(&release.join("include/stdio.h"), "/* staged */\n");
        let product = root.join("target/product");
        put(&product.join("fast/hot-text.pre-group.a"), "!<arch>\n1\n");
        put(&d.join("bin/xtask-key-lines"), "xtask 1\n");
        put(&d.join("bin/ld"), "ld 1\n");
        put(&d.join("outside/h.h"), "#define H 1\n");
        // A trace probe including a header outside the tree (as the system headers are).
        put(&root.join(PROBES_DIR).join("p_true.c"), &format!("#include \"{}\"\nint v = H;\n", d.join("outside/h.h").display()));
        Fx { key_lines: d.join("bin/xtask-key-lines"), tool: d.join("bin/ld"), outside: d.join("outside/h.h"), root, release, product }
    }

    fn env_of(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        let v: Vec<(String, String)> = pairs.iter().map(|(k, x)| (k.to_string(), x.to_string())).collect();
        move |k: &str| v.iter().find(|(n, _)| n == k).map(|(_, x)| x.clone())
    }

    fn ctx<'a>(f: &'a Fx, env: &'a dyn Fn(&str) -> Option<String>, names: &[&str], flags: &str) -> Ctx<'a> {
        Ctx { root: &f.root, xtask: vec![fs::read_to_string(&f.key_lines).unwrap().trim_end().to_string()], env, env_names: names.iter().map(|s| s.to_string()).collect(), tools: vec![("ld".into(), Some(f.tool.clone()))], versions: vec!["rustc 1.0".into()], flags: flags.into(), cc: "cc".into() }
    }

    fn set_key_of(f: &Fx, pairs: &[(&str, &str)], flags: &str) -> String {
        let env = env_of(pairs);
        let names: Vec<&str> = pairs.iter().map(|(k, _)| *k).collect();
        set_key(&ctx(f, &env, &names, flags), &f.release).unwrap()
    }

    /// [`set_present`] for the key of `pairs` and `flags` (PRECHECK-WASTE-CHECKS's probe).
    fn present_of(f: &Fx, pairs: &[(&str, &str)], flags: &str) -> bool {
        let env = env_of(pairs);
        let names: Vec<&str> = pairs.iter().map(|(k, _)| *k).collect();
        set_present(&ctx(f, &env, &names, flags), &f.release).unwrap()
    }

    /// Finishes the set (products, marker, manifest) and stores it under the key of `pairs` and `flags`.
    fn build_and_store(f: &Fx, pairs: &[(&str, &str)], flags: &str) -> Sets {
        let key = set_key_of(f, pairs, flags);
        put(&f.release.join("libc.so.6"), "\x7fELF libc\n");
        put(&f.release.join("charmaps/UTF-8.gz"), "gz\n");
        put(&f.release.join(".profile"), "fast\n");
        put(&f.product.join("fast/hot-text.list"), "f1\nf2\n");
        put(&f.product.join("placeholders/libnsl.so.1.bodies.c"), "int x;\n");
        let h = crate::import::Header { tag: "src-1".into(), head: "unknown".into(), toolchain: vec![], profile: flags.into() };
        crate::import::write_manifest(&f.release, &h).unwrap();
        let s = Sets { dir: f.root.join(DIR).join("sets"), key, text: String::new(), test: f.root.join(crate::so::TEST_DIR) };
        s.store(&f.release, &f.product, "fast");
        assert!(s.dir.join(&s.key).join(KEY_TEXT).is_file(), "the stored entry keeps its key text");
        s
    }

    /// The products as a fresh build starts them: the staged headers only.
    fn clear(f: &Fx) {
        crate::so::clear_products(&f.release).unwrap();
        put(&f.release.join("include/stdio.h"), "/* staged */\n");
    }

    /// The claim of every input class: after `change`, the build's key is another, so no stored set serves it
    /// (the products are built again), while the unchanged inputs are served.
    fn assert_rebuilds(tag: &str, change: impl FnOnce(&Fx) -> (Vec<(&'static str, &'static str)>, &'static str)) {
        let f = fx(tag);
        let base = [("NIJI_LAYOUT_TRACE", "ungrouped")];
        let stored = build_and_store(&f, &base, "fast ungrouped");
        clear(&f);
        // PRECHECK-WASTE-CHECKS: the probe sees the stored set, and leaves the last build's key text.
        let text = fs::read_to_string(f.root.join(DIR).join("set.key")).unwrap();
        assert!(present_of(&f, &base, "fast ungrouped"), "{tag}: the probe must see the stored set");
        assert_eq!(fs::read_to_string(f.root.join(DIR).join("set.key")).unwrap(), text, "{tag}: the probe must not write set.key");
        assert!(stored.restore(&f.release, &f.product, "fast").unwrap(), "{tag}: the unchanged inputs are served");
        clear(&f);
        let (pairs, flags) = change(&f);
        assert!(!present_of(&f, &pairs, flags), "{tag}: the probe must see no set for a changed input");
        let key = set_key_of(&f, &pairs, flags);
        assert_ne!(key, stored.key, "{tag}: the change must change the key");
        let s = Sets { dir: f.root.join(DIR).join("sets"), key, text: String::new(), test: f.root.join(crate::so::TEST_DIR) };
        assert!(!s.restore(&f.release, &f.product, "fast").unwrap(), "{tag}: a changed input must rebuild the products");
        assert!(!f.release.join(".profile").exists());
    }

    #[test]
    fn a_tree_file_change_rebuilds_the_products() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): a table, a Rust source and a C source of the tree.
        assert_rebuilds("tree-table", |f| {
            put(&f.root.join("spec/abi/versions.tsv"), "name\tversion\nx\tGLIBC_2.2.5\n");
            (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast ungrouped")
        });
        assert_rebuilds("tree-rust", |f| {
            put(&f.root.join("crates/c/src/lib.rs"), "pub fn f() { g() }\n");
            (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast ungrouped")
        });
        assert_rebuilds("tree-new-file", |f| {
            put(&f.root.join("csys/src/new.c"), "int y;\n");
            (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast ungrouped")
        });
    }

    #[test]
    fn a_change_of_a_product_build_xtask_source_rebuilds_the_products() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE, PRODUCT-CACHE-KEY-XTASK): the steps, their constants and
        // flags live in the product-build sources of xtask, whose key lines stand in here.
        assert_rebuilds("checker", |f| {
            put(&f.key_lines, "xtask 2\n");
            (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast ungrouped")
        });
    }

    #[test]
    fn a_change_of_a_tool_rebuilds_the_products() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): a tool of the same version string with other bytes.
        assert_rebuilds("tool", |f| {
            put(&f.tool, "ld 1 patched\n");
            (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast ungrouped")
        });
    }

    #[test]
    fn a_change_of_an_output_changing_variable_rebuilds_the_products() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): the layout switch, the full profile, the compiler flags
        // and the archiver.
        for (tag, extra) in [("env-trace", ("NIJI_LAYOUT_TRACE", "1")), ("env-full", ("NIJI_FULL_PROFILE", "1")), ("env-rustflags", ("RUSTFLAGS", "-Copt-level=1")), ("env-ar", ("AR", "llvm-ar"))] {
            assert_rebuilds(tag, |_| {
                let mut v = vec![("NIJI_LAYOUT_TRACE", "ungrouped")];
                if extra.0 == "NIJI_LAYOUT_TRACE" {
                    v = vec![extra];
                } else {
                    v.push(extra);
                }
                (v, "fast ungrouped")
            });
        }
    }

    #[test]
    fn a_change_of_the_profile_or_layout_rebuilds_the_products() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): `<profile> <layout>`.
        assert_rebuilds("flags-profile", |_| (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "release ungrouped"));
        assert_rebuilds("flags-layout", |_| (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast traced"));
    }

    #[test]
    fn a_change_of_the_staged_headers_rebuilds_the_products() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): the staged headers copy the host's kernel UAPI headers,
        // which are not in the tree.
        assert_rebuilds("staged", |f| {
            put(&f.release.join("uapi/linux/types.h"), "/* host */\n");
            (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast ungrouped")
        });
    }

    #[test]
    fn a_change_of_a_system_header_a_probe_includes_rebuilds_the_products() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): the trace compiles its probes with the system headers.
        let f = fx("probe");
        let a = probe_lines(&f.root, "cc").unwrap();
        put(&f.outside, "#define H 2\n");
        let b = probe_lines(&f.root, "cc").unwrap();
        assert_eq!(a.len(), 1);
        assert_ne!(a, b, "a header outside the tree that a probe includes is a key input");
        assert_rebuilds("probe-set", |f| {
            put(&f.outside, "#define H 3\n");
            (vec![("NIJI_LAYOUT_TRACE", "ungrouped")], "fast ungrouped")
        });
    }

    #[test]
    fn a_modification_time_alone_keeps_the_key() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): contents only, never modification times, and no
        // build output or bytecode cache.
        let f = fx("mtime");
        let a = set_key_of(&f, &[], "fast traced");
        let file = fs::File::options().write(true).open(f.root.join("spec/abi/versions.tsv")).unwrap();
        file.set_modified(std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000)).unwrap();
        put(&f.root.join("target/junk"), "other build output\n");
        // A test run's Python bytecode beside a tool of the tree.
        put(&f.root.join("spec/tools/__pycache__/probe.cpython-312.pyc"), "bytecode\n");
        assert_eq!(a, set_key_of(&f, &[], "fast traced"));
        put(&f.root.join("tools/hottext/keys.py"), "print(1)\n");
        assert_ne!(a, set_key_of(&f, &[], "fast traced"), "the Python source itself is a key input");
    }

    #[test]
    fn a_change_outside_the_product_inputs_keeps_the_key() {
        // no spec clause: tooling (PRODUCT-CACHE-KEY-INPUTS): a document, a test, a spec tool or table the build does
        // not read, or a non-product crate's data keep the set and the trace; a product input changes both.
        let f = fx("narrow");
        let env = env_of(&[]);
        let archive = f.product.join("fast/hot-text.pre-group.a");
        let keys = |f: &Fx| (set_key_of(f, &[], "fast traced"), trace_key(&ctx(f, &env, &[], "fast"), &archive).unwrap());
        let a = keys(&f);
        let text_of = |kind: &str| sha256_text(&fs::read_to_string(f.root.join(DIR).join(format!("{kind}.key"))).unwrap()).unwrap();
        assert_eq!(text_of("trace"), a.1, "the trace key's text is left beside the cache");
        assert_eq!(text_of("set"), set_key_of(&f, &[], "fast traced"), "the set key's text is left beside the cache");
        put(&f.root.join("docs/notes.md"), "a document\n");
        put(&f.root.join("crates/c/tests/t.rs"), "#[test] fn t() {}\n");
        put(&f.root.join("crates/c/data.tsv"), "another row\n");
        put(&f.root.join("spec/tools/probe.py"), "print(1)\n");
        put(&f.root.join("spec/abi/visibility.tsv"), "header\tname\n");
        put(&f.root.join("handoff/X.md"), "a note\n");
        assert_eq!(a, keys(&f), "files the product build does not read keep both keys");
        assert_eq!(a.0, set_key_of(&f, &[(READS_ENV, "strict")], "fast traced"), "a strict build shares the plain build's entries");
        assert_eq!(a.0, set_key_of(&f, &[(crate::tracedset::BASE_ENV, "/b")], "fast traced"), "the traced-set base, read after the build, is no key input");
        for (p, text) in [("spec/abi/versions.tsv", "name\tversion\ny\tGLIBC_2.3\n"), ("spec/encoding/charmaps.tsv", "UTF-8\n"), ("scripts/niji-cc", "#!/bin/sh\n"), ("crates/c/Cargo.toml", "[package]\n")] {
            let before = keys(&f);
            put(&f.root.join(p), text);
            let after = keys(&f);
            assert_ne!(before.0, after.0, "{p}: a product input changes the set key");
            assert_ne!(before.1, after.1, "{p}: a product input changes the trace key");
        }
    }

    #[test]
    fn the_strict_read_switch_is_in_no_part_of_the_host_key() {
        // no spec clause: tooling (PRODUCT-CACHE-KEY-INPUTS): every host line (env_lines and layout_verdict's
        // NIJI_* lines) leaves NIJI_SO_READS out, so a strict build stores the entry a plain build looks up; another
        // NIJI_ variable still changes the lines (the comparison sees those parts).
        let f = fx("strict-host");
        let lines = |pairs: &[(&str, &str)]| {
            // The given variables over the process's (PATH and the compiler's for the host's tools).
            let given = env_of(pairs);
            let env = |k: &str| given(k).or_else(|| std::env::var(k).ok());
            let names = pairs.iter().map(|(k, _)| k.to_string()).collect();
            host_lines(&Ctx::of_names(&f.root, &env, names, "fast".into()).unwrap()).unwrap()
        };
        let plain = lines(&[]);
        assert_eq!(plain, lines(&[(READS_ENV, "strict")]), "the strict switch keeps the host lines");
        let root = f.root.display().to_string();
        assert_eq!(plain, lines(&[(VIEW_ENV, &root), (VIEW_OUTSIDE_ENV, "5")]), "the build's own view keeps the host lines");
        assert_ne!(plain, lines(&[("NIJI_FULL_PROFILE", "1")]), "a NIJI_ variable that changes the build changes them");
    }

    #[test]
    fn a_gate_entry_serves_a_plain_build_at_the_same_tree() {
        // no spec clause: tooling (PRODUCT-CACHE-KEY-ENV): the gate's products step stores its set from its own view
        // of the tree (NIJI_SO_VIEW, NIJI_SO_VIEW_OUTSIDE) under NIJI_SO_READS=key; a plain `cargo xtask so` at the
        // same tree, with none of the three, without the LC_CTYPE python3 gives the view's children, and with another
        // LANG and CARGO_BUILD_JOBS (D-X.277), is a hit on that entry.
        let f = fx("gate-then-plain");
        let root = f.root.display().to_string();
        let gate = [(READS_ENV, READS_KEY), (VIEW_ENV, root.as_str()), (VIEW_OUTSIDE_ENV, "5"), (JOBS_ENV, "6"), ("LC_CTYPE", "C.UTF-8"), ("LC_ALL", "C")];
        let stored = build_and_store(&f, &gate, "fast traced");
        clear(&f);
        let shell = [("LANG", "en_US.UTF-8"), ("LC_ALL", "de_DE.UTF-8"), ("LC_COLLATE", "en_US.UTF-8"), ("LANGUAGE", "de"), (JOBS_ENV, "60")];
        assert!(present_of(&f, &shell, "fast traced"), "a plain build must see the gate's set");
        let plain = Sets { dir: f.root.join(DIR).join("sets"), key: set_key_of(&f, &shell, "fast traced"), text: String::new(), test: f.root.join(crate::so::TEST_DIR) };
        assert_eq!(plain.key, stored.key, "a plain build must take the gate's key");
        assert!(plain.restore(&f.release, &f.product, "fast").unwrap(), "a plain build must be served the gate's products");
    }

    #[test]
    fn a_build_that_opened_a_file_outside_the_key_stores_nothing() {
        // no spec clause: tooling (PRODUCT-CACHE-KEY-INPUTS): the watcher (tools/so_reads.py) sees every open of a
        // tree file, and the store decision follows it.
        let f = fx("watch");
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(READS_SCRIPT);
        put(&f.root.join(READS_SCRIPT), &fs::read_to_string(&script).unwrap());
        put(&f.root.join("docs/x.md"), "a document\n");
        if let Err(e) = Reads::start(&f.root) {
            println!("skipped: this host gives no unprivileged fanotify watcher ({e})");
            return;
        }
        watch_reads(&f.root);
        fs::read(f.root.join("crates/c/src/lib.rs")).unwrap();
        assert!(reads_in_key(&f.root, "test").unwrap(), "only key inputs opened: stored");
        fs::read(f.root.join("docs/x.md")).unwrap();
        assert!(!reads_in_key(&f.root, "test").unwrap(), "a document opened: not stored");
        let reads = READS.lock().unwrap().as_mut().unwrap().so_far().unwrap();
        assert!(reads.contains(&"crates/c/src/lib.rs".to_string()) && reads.contains(&"docs/x.md".to_string()), "{reads:?}");
        *READS.lock().unwrap() = None;
    }

    const VIEW_CHILD: &str = "XTASK_SO_VIEW_CHILD";
    const VIEW_NS: &str = "XTASK_SO_VIEW_NS";

    /// This process's user and mount namespaces.
    fn own_ns() -> String {
        ["user", "mnt"].map(|n| fs::read_link(format!("/proc/self/ns/{n}")).unwrap().display().to_string()).join(" ")
    }

    /// Runs the view test's build side under so_view.py over the tree `d` (with `overlay`: a so_view.py whose overlay
    /// mount names that file system type), and reads docs/test.md beside it: its `so-view: none` line if it printed
    /// one, its `view` line and the reads its watcher saw.
    fn view_build(d: &Path, overlay: Option<&str>) -> (Option<String>, String, Vec<String>) {
        use std::io::{BufRead, Write};
        use std::process::{Command, Stdio};
        let mut cmd = Command::new("python3");
        cmd.arg("-I");
        match overlay {
            None => cmd.arg(d.join(VIEW_SCRIPT)),
            Some(t) => cmd.arg("-c").arg(format!("import sys; sys.dont_write_bytecode = True; sys.path.insert(0, sys.argv[1]); import so_view; so_view.OVERLAY = b'{t}'; sys.exit(so_view.main(sys.argv[2:]))")).arg(d.join("tools")),
        };
        let mut child = cmd
            .arg(d)
            .arg("--")
            // As the gate names it (`affected/run.rs`): this process's image, which the view itself may not open.
            .arg(format!("/proc/{}/exe", std::process::id()))
            .arg("--exact")
            .arg(format!("{}::a_build_in_its_own_view_sees_its_children_and_not_a_test_beside_it", module_path!().split_once("::").map_or(module_path!(), |(_, m)| m)))
            .args(["--nocapture", "--test-threads", "1"])
            .env(VIEW_CHILD, d)
            .env(VIEW_NS, own_ns())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut out = std::io::BufReader::new(child.stdout.take().unwrap());
        let mut none = None;
        let mut next = |want: &str| -> String {
            loop {
                let mut l = String::new();
                assert_ne!(out.read_line(&mut l).unwrap(), 0, "the build side ended before `{want}`");
                if l.starts_with("so-view: none") {
                    none = Some(l.trim_end().to_string());
                } else if l.starts_with(want) {
                    return l.trim_end().to_string();
                }
            }
        };
        let view = next("view ");
        fs::read(d.join("docs/test.md")).unwrap();
        child.stdin.as_mut().unwrap().write_all(b"go\n").unwrap();
        let reads = next("reads ").trim_start_matches("reads ").split(' ').map(String::from).collect();
        assert!(child.wait().unwrap().success(), "the build side failed");
        (none, view, reads)
    }

    #[test]
    fn a_build_in_its_own_view_sees_its_children_and_not_a_test_beside_it() {
        // no spec clause: tooling (D-X.191): the products step runs in tools/so_view.py's view of the tree, so the
        // watcher it starts records an out-of-key open by a child of the build (which stops the store) and not one by
        // a process outside (a test beside the build), and a write outside target/ fails there. When the view fails
        // inside its new namespace (an overlay mount refused), the build runs in this process's own namespaces, where
        // its watcher sees the read beside it, so it stores nothing. A trace in the view (tools/hottext/runner.sh) runs
        // outside it, in this process's user namespace as in a build without the view, and its status comes back.
        use std::io::BufRead;
        use std::os::unix::process::ExitStatusExt;
        use std::process::Command;
        if let Some(root) = std::env::var_os(VIEW_CHILD) {
            // The build's side (this test binary run again by so_view.py).
            let root = PathBuf::from(root);
            let mut r = Reads::start_on(&root, &root, &root.join("target/watch")).unwrap();
            Command::new("sh").arg("-c").arg("cat docs/build.md >/dev/null").current_dir(&root).status().unwrap();
            let wrote = fs::write(root.join("docs/new.md"), "x").map_err(|e| e.raw_os_error());
            let ns = if std::env::var(VIEW_NS).ok() == Some(own_ns()) { "own" } else { "new" };
            // On a line of its own: the harness has written `test <name> ... ` with no newline before it.
            println!("\nview {} write {wrote:?} ns {ns}", std::env::var_os(VIEW_ENV).is_some());
            std::io::stdin().lock().read_line(&mut String::new()).unwrap();
            println!("\nreads {}", r.so_far().unwrap().join(" "));
            return;
        }
        // Below the real target/ (a private /tmp is itself another route to its file system, which the view refuses).
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../target/tmp/xtask-so-view-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        for s in [READS_SCRIPT, VIEW_SCRIPT, "tools/hottext/runner.sh", "tools/hottext/guard.py", "tools/hottext/outside.py"] {
            put(&d.join(s), &fs::read_to_string(repo.join(s)).unwrap());
        }
        put(&d.join("docs/build.md"), "read by the build\n");
        put(&d.join("docs/test.md"), "read by a test beside it\n");
        put(&d.join("target/junk"), "build output\n");
        // The view is refused when its overlay would not be the only route to the tree: another mount of the same
        // file system showing it, or a mount inside it (target/ excepted, which is bound back).
        let refusal = |mounts: &str| -> String {
            let py = "import sys; sys.dont_write_bytecode = True; sys.path.insert(0, sys.argv[1]); import so_view; print(so_view.refusal('/srv/x/tree', sys.argv[2]))";
            let o = Command::new("python3").args(["-I", "-c", py]).arg(d.join("tools")).arg(mounts).output().unwrap();
            assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
            String::from_utf8_lossy(&o.stdout).trim().to_string()
        };
        let base = "1 0 8:1 / / rw - ext4 /dev/sda rw\n";
        assert_eq!(refusal(base), "None");
        assert_eq!(refusal(&format!("{base}2 1 0:9 / /srv/x/tree/target rw - tmpfs t rw\n")), "None");
        assert_eq!(refusal(&format!("{base}2 1 8:1 /srv/x /mnt/alias rw - ext4 /dev/sda rw\n")), "the tree is also reachable through the mount at /mnt/alias");
        assert_eq!(refusal(&format!("{base}2 1 0:9 / /srv/x/tree/sub rw - tmpfs t rw\n")), "/srv/x/tree/sub is a mount inside the tree");
        // Why no view: a step a host without the capability refuses (no user namespace, or one with no capability,
        // as under a restriction of unprivileged user namespaces), else None.
        let absent = |why: &str, overlay: bool| {
            let eperm = ["/proc/self/setgroups: ", "/proc/self/uid_map: ", "/proc/self/gid_map: ", "mount --make-rprivate /: ", "mount tmpfs: "].map(|s| format!("{s}Operation not permitted"));
            let mut steps: Vec<&str> = eperm.iter().map(String::as_str).collect();
            steps.push("unshare: ");
            if overlay {
                steps.push("mount overlay: ");
            }
            steps.iter().any(|s| why.starts_with(&format!("so-view: none ({s}")))
        };
        // On every host: no view (here an overlay type that does not exist) runs the build in the real tree.
        let (none, view, reads) = view_build(&d, Some("so-view-no-such-fs"));
        let none = none.expect("a view not made is named");
        assert_eq!(view, "view false write Ok(()) ns own", "a view not made: the build runs in the real tree, in no new namespace ({none})");
        assert!(outside_key(&reads, &Default::default()).contains(&"docs/test.md".to_string()), "its watcher sees the read beside it, so it stores nothing: {reads:?}");
        fs::remove_file(d.join("docs/new.md")).unwrap();
        // Only a missing capability skips: another failure here would stop every gate's store unseen.
        let skip = |why: &str| {
            let _ = fs::remove_dir_all(&d);
            println!("skipped: this host gives no unprivileged user namespace with an overlay: {why}");
        };
        if absent(&none, false) {
            return skip(&none);
        }
        assert!(none.starts_with("so-view: none (mount overlay: "), "the namespace was made, and the overlay mount fails: {none}");
        let (none, view, reads) = view_build(&d, None);
        if let Some(why) = none {
            assert!(absent(&why, true), "no view for a reason other than a missing capability: {why}");
            return skip(&why);
        }
        assert_eq!(view, "view true write Err(Some(30)) ns new", "inside the view, and a write outside target/ fails with EROFS");
        assert!(reads.contains(&"docs/build.md".to_string()), "the build's grandchild's open is seen: {reads:?}");
        assert!(!reads.contains(&"docs/test.md".to_string()), "an open beside the build is not: {reads:?}");
        assert_eq!(outside_key(&reads, &Default::default()), ["docs/build.md"], "so the build's open stops the store");
        assert!(!d.join("docs/new.md").exists());
        // so_view.py waits for the command in the view and ends as it ended.
        let ended = |script: &str| {
            let o = Command::new("python3").arg("-I").arg(d.join(VIEW_SCRIPT)).arg(&d).args(["--", "/bin/sh", "-c", script]).output().unwrap();
            assert!(!String::from_utf8_lossy(&o.stdout).contains("so-view: none"), "{}", String::from_utf8_lossy(&o.stdout));
            o.status
        };
        assert_eq!(ended("exit 7").code(), Some(7), "a build that fails in the view fails the step");
        assert_eq!(ended("kill -TERM $$").signal(), Some(15), "a build killed by a signal in the view ends the step by it");
        assert_eq!(ended("kill -KILL $$").signal(), Some(9), "a build killed by SIGKILL (which cannot be caught) ends the step by it");
        // A trace run in the view as the products build runs it (runner.sh, its tracer replaced) leaves the view.
        let tracer = d.join("target/tracer");
        put(&tracer, "#!/bin/sh\nreadlink /proc/self/ns/user > \"$HOT_TEXT_OUT\"\nexit 3\n");
        fs::set_permissions(&tracer, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let drive = "here=$1/tools/hottext; work=$1/target/trace; mkdir -p \"$work\"; . \"$here/runner.sh\"; run_traced \"$work/names\" \"$work/log\" X=1 -- /bin/true; wait";
        let o = Command::new("python3").arg("-I").arg(d.join(VIEW_SCRIPT)).arg(&d).args(["--", "/bin/bash", "-c", drive, "drive"]).arg(&d).env("HOTTEXT_GDB", &tracer).output().unwrap();
        let said = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
        assert!(o.status.success() && !said.contains("so-view: none"), "the trace's build side in the view: {said}");
        let traced = fs::read_to_string(d.join("target/trace/names")).unwrap_or_default();
        let user = own_ns().split_whitespace().next().unwrap().to_string();
        assert_eq!(traced.trim(), user, "a trace in the view runs its tracer in this process's user namespace, as a build without the view does: {said}");
        assert_eq!(fs::read_to_string(d.join("target/trace/log.rc")).unwrap_or_default().trim(), "3", "the tracer's status comes back through the view: {said}");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn the_key_takes_what_the_build_reads() {
        // no spec clause: tooling (PRODUCT-CACHE-KEY-INPUTS): the input list against the reads of a full build.
        let crates: std::collections::BTreeSet<String> = ["core".to_string()].into();
        for p in ["Cargo.lock", ".cargo/config.toml", "crates/core/src/lib.rs", "crates/core/build.rs", "crates/core/data/x.tsv", "crates/native/src/aio.rs", "crates/native/examples/demo/mod.rs", "crates/core/examples/e.rs", "crates/spectest/Cargo.toml", "csys/README.md", "include/niji/native.h", "libc-include/sys/types.h", "spec/abi/versions.tsv", "spec/encoding/unicode/ISO8859/8859-2.TXT", "spec/iconv-aliases.tsv", "tools/hottext/probes/p_true.c", PAGE_FAULTS, FAULT_COUNT_H] {
            assert_eq!(in_key(p, &crates), p != "spec/iconv-aliases.tsv", "{p}");
        }
        for p in ["crates/core/tests/t.rs", "crates/core/tests/oracle/x.c", "crates/native/src/tests/t.rs", "crates/native/link/nounwind.c", "crates/native/examples/data.txt", "docs/x.md", "spec/abi/visibility.tsv", "spec/tools/probe.py", "tools/deb/rules", "xtask/src/so.rs", "cargo.toml", "libc-includes/x.h"] {
            assert!(!in_key(p, &crates), "{p}");
        }
        let reads = parse_reads("read Cargo.lock\nread docs/x.md\nread .synced\nunknown y.txt\nread docs/x.md\n").unwrap();
        assert_eq!(outside_key(&reads, &crates), ["?y.txt", "docs/x.md"], "an unplaced open is never in the key; .synced is no input");
        assert!(outside_key(&parse_reads("read Cargo.lock\nread csys/a.c\n").unwrap(), &crates).is_empty());
        assert!(parse_reads("read Cargo.lock\noverflow\n").is_err(), "a record with dropped events proves nothing");
    }

    #[test]
    fn a_restored_set_is_the_stored_one_and_a_damaged_entry_is_a_miss() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): every copy is checked by sha256, the marker last.
        let f = fx("restore");
        put(&f.product.join("fast/libc-so/hot-text.signatures"), "k\tdyn-true\n");
        let s = build_and_store(&f, &[], "fast traced");
        let before = fs::read_to_string(f.release.join(crate::import::MANIFEST)).unwrap();
        clear(&f);
        fs::remove_file(f.product.join("fast/hot-text.list")).unwrap();
        // D-X.276: another build's lists in the tree (libc.so.6's, and one this set has not) never outlive a hit.
        put(&f.product.join("fast/libc-so/hot-text.signatures"), "other\tdyn-true\n");
        put(&f.product.join("fast/libc-so/stale.list"), "x\n");
        put(&f.product.join("fast/ldso-text.signatures"), "x\ttrue\n");
        assert!(s.restore(&f.release, &f.product, "fast").unwrap());
        assert_eq!(fs::read(f.release.join("libc.so.6")).unwrap(), b"\x7fELF libc\n");
        assert_eq!(fs::read(f.product.join("fast/hot-text.list")).unwrap(), b"f1\nf2\n");
        assert_eq!(fs::read(f.product.join("fast/libc-so/hot-text.signatures")).unwrap(), b"k\tdyn-true\n");
        assert!(!f.product.join("fast/libc-so/stale.list").exists() && !f.product.join("fast/ldso-text.signatures").exists());
        assert_eq!(fs::read(f.release.join(".profile")).unwrap(), b"fast\n");
        crate::import::write_manifest(&f.release, &crate::import::Header { tag: "src-1".into(), head: "unknown".into(), toolchain: vec![], profile: "fast traced".into() }).unwrap();
        assert_eq!(before, fs::read_to_string(f.release.join(crate::import::MANIFEST)).unwrap());
        // A stored product whose bytes changed.
        put(&f.root.join(DIR).join("sets").join(&s.key).join("files/products/libc.so.6"), "\x7fELF other\n");
        clear(&f);
        assert!(!s.restore(&f.release, &f.product, "fast").unwrap());
        assert!(!f.release.join(".profile").exists(), "a set that does not verify has no profile marker");
        // The test links (target/niji-test) are the set's too: build A, build B, then A again from the cache in one
        // tree; the links and libc-by-path.so are A's, and a link only B made is gone.
        let test = f.root.join(crate::so::TEST_DIR);
        put(&f.release.join("libc.so.6"), "\x7fELF libc\n");
        put(&test.join("gencat"), "gencat tag A\n");
        put(&test.join("libc-by-path.so"), "libc tag A\n");
        let a = build_and_store(&f, &[], "fast traced");
        let index = fs::read_to_string(a.dir.join(&a.key).join("index")).unwrap();
        assert!(index.contains(" gencat\n"), "the entry lists the test links");
        put(&test.join("gencat"), "gencat tag B\n");
        put(&test.join("libc-by-path.so"), "libc tag B\n");
        put(&test.join("iconv"), "iconv tag B\n");
        clear(&f);
        assert!(a.restore(&f.release, &f.product, "fast").unwrap());
        assert_eq!(fs::read(test.join("gencat")).unwrap(), b"gencat tag A\n", "a hit restores the test links");
        assert_eq!(fs::read(test.join("libc-by-path.so")).unwrap(), b"libc tag A\n");
        assert!(!test.join("iconv").exists(), "a test link the entry lacks never outlives a hit");
        // A stored test link whose bytes changed, or a record naming a path outside the directory: a miss.
        put(&a.dir.join(&a.key).join("files/test/gencat"), "gencat other\n");
        clear(&f);
        assert!(!a.restore(&f.release, &f.product, "fast").unwrap());
        let mut records = read_index(&a.dir.join(&a.key), SET_MAGIC, &a.key).unwrap().unwrap();
        records.push("test file 00 ../niji/libc.so.6".into());
        let entry = a.dir.join(&a.key);
        let e = restore_records(&entry, &records, &f.release, &f.product, Some(&test), "fast").unwrap_err();
        assert!(e.contains("leaves its directory"), "{e}");
        // An index whose text no longer matches its sum.
        let s = build_and_store(&f, &[], "fast traced");
        let idx = f.root.join(DIR).join("sets").join(&s.key).join("index");
        let t = fs::read_to_string(&idx).unwrap().replace("product file", "product  file");
        fs::write(&idx, t).unwrap();
        clear(&f);
        assert!(!s.restore(&f.release, &f.product, "fast").unwrap());
    }

    #[test]
    fn the_trace_key_follows_the_archive_and_not_the_rust_sources() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): the trace links the pre-group archive, a cargo output.
        let f = fx("trace");
        let env = env_of(&[]);
        let archive = f.product.join("fast/hot-text.pre-group.a");
        let k = |f: &Fx| trace_key(&ctx(f, &env, &[], "fast"), &archive).unwrap();
        let a = k(&f);
        put(&f.root.join("crates/c/src/lib.rs"), "pub fn f() { /* a test-only change */ }\n");
        assert_eq!(a, k(&f), "a Rust source reaches the trace only through the archive");
        put(&archive, "!<arch>\n2\n");
        let b = k(&f);
        assert_ne!(a, b, "another archive is another trace");
        put(&f.root.join("tools/hottext/regen.sh"), "#!/bin/sh\n");
        assert_ne!(b, k(&f), "a trace script is a trace input");
        put(&f.key_lines, "xtask 3\n");
        assert_ne!(b, k(&f));
        let lists = f.product.join("fast");
        put(&lists.join("hot-text.list"), "f1\n");
        trace_store(&f.root, &b, &lists, &["hot-text.list".to_string(), "missing.keys".to_string()], &["so: trace-at-build: hot-text: 1".to_string()]);
        put(&lists.join("hot-text.list"), "stale\n");
        assert_eq!(trace_restore(&f.root, &b, &lists).unwrap(), Some(vec!["so: trace-at-build: hot-text: 1".to_string()]));
        assert_eq!(fs::read(lists.join("hot-text.list")).unwrap(), b"f1\n");
        assert_eq!(trace_restore(&f.root, &a, &lists).unwrap(), None);
        put(&f.root.join(DIR).join("traces").join(&b).join("files/lists/hot-text.list"), "f9\n");
        assert_eq!(trace_restore(&f.root, &b, &lists).unwrap(), None, "a stored list that changed is a miss");
    }

    #[test]
    fn the_train_and_the_opt_out_never_use_the_cache() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): as the layout verdict cache.
        assert_eq!(mode(&env_of(&[("NIJI_TRAIN", "1")])), Mode::Train);
        assert_eq!(mode(&env_of(&[(OFF_ENV, "0")])), Mode::Off);
        assert_eq!(mode(&env_of(&[("NIJI_TRAIN", "0")])), Mode::Use);
        assert_eq!(mode(&env_of(&[])), Mode::Use);
    }

    #[test]
    fn eviction_keeps_the_entries_used_last() {
        // no spec clause: tooling (XTASK-SO-PRODUCT-CACHE): a use count orders them, never a time.
        let f = fx("evict");
        let kind = f.root.join(DIR).join("traces");
        for k in ["k1", "k2", "k3"] {
            write_entry(&kind, k, TRACE_MAGIC, &[], &[]).unwrap();
        }
        stamp(&kind.join("k1"), &kind);
        evict(&kind, 2);
        assert!(kind.join("k1").exists() && kind.join("k3").exists() && !kind.join("k2").exists());
    }

    // no spec clause (PLANTS-ONE-BASELINE): a plants run's kept baseline set restores into another copy exactly (the
    // products, the side files, the same manifest; a partial rebuild may start on it), and a set that does not verify leaves the copy unfinished (no
    // manifest, no profile marker), so its own product build runs
    #[test]
    fn a_kept_baseline_set_restores_exactly_or_not_at_all() {
        let base = std::env::temp_dir().join(format!("xtask-so-snapshot-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (one, keep) = (base.join("copy-1"), base.join("kept"));
        let put = |p: &Path, t: &str| {
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, t).unwrap();
        };
        put(&one.join("target/niji/libc.a"), "archive");
        put(&one.join("target/niji/include/stdio.h"), "header");
        put(&one.join("target/niji/.profile"), "fast\n");
        put(&one.join("target/product/fast/start-up.lists"), "lists");
        let header = crate::import::Header { tag: "plants-warm".into(), head: "h".into(), toolchain: vec!["rustc 1".into()], profile: "fast ungrouped".into() };
        crate::import::write_manifest(&one.join("target/niji"), &header).unwrap();
        assert_eq!(snapshot(&keep, "ungrouped", &one, "fast").unwrap(), 3);
        let two = base.join("copy-2");
        assert_eq!(restore_snapshot(&keep, "ungrouped", &two).unwrap(), 3);
        for f in ["target/niji/libc.a", "target/niji/include/stdio.h", "target/niji/.profile", "target/niji/.products-manifest", "target/product/fast/start-up.lists"] {
            assert_eq!(fs::read(two.join(f)).unwrap(), fs::read(one.join(f)).unwrap(), "{f}");
        }
        // SO-MUTANT-PRODUCTS: a plant's partial rebuild starts on the restored set as on one its copy built.
        let set = crate::so::Products::parse("libc").unwrap();
        assert_eq!(crate::so::partial_refused(&two.join("target/niji"), &header, crate::hotlists::Layout::Ungrouped, &set), None);
        // A kept file that changed, and a copy that already holds an unlisted product: neither is taken.
        let three = base.join("copy-3");
        put(&three.join("target/niji/stray.so"), "earlier");
        let e = restore_snapshot(&keep, "ungrouped", &three).unwrap_err();
        assert!(e.contains("stray.so"), "{e}");
        put(&keep.join("ungrouped/files/products/libc.a"), "mutant");
        let e = restore_snapshot(&keep, "ungrouped", &base.join("copy-4")).unwrap_err();
        assert!(e.contains("libc.a"), "{e}");
        for c in ["copy-3", "copy-4"] {
            for f in [".products-manifest", ".profile"] {
                assert!(!base.join(c).join("target/niji").join(f).exists(), "{c}: {f} left by a set that did not verify");
            }
        }
        // The manifest is checked too: one whose header differs from the restored set's is refused.
        put(&keep.join("ungrouped/files/products/libc.a"), "archive");
        let kept = fs::read_to_string(keep.join("ungrouped").join(SNAPSHOT_MANIFEST)).unwrap();
        put(&keep.join("ungrouped").join(SNAPSHOT_MANIFEST), &kept.replacen("libc.a", "libc.b", 1));
        let e = restore_snapshot(&keep, "ungrouped", &base.join("copy-5")).unwrap_err();
        assert!(e.contains("manifest differs"), "{e}");
        assert!(!base.join("copy-5/target/niji/.products-manifest").exists());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn a_read_outside_the_key_fails_only_a_build_in_its_own_view_under_the_gate_switch() {
        // no spec clause: tooling (D-X.191): the agent gate's products step (`key`) fails on a read outside the key
        // only where every open is the build's; strict fails on any refusal; unset never fails.
        let cases = [
            ("strict", false, false),
            ("strict", true, true),
            (READS_KEY, false, true),
            (READS_KEY, true, false),
            (READS_KEY, true, true),
            ("", true, true),
        ];
        let got: Vec<bool> = cases.iter().map(|&(m, view, out)| refusal_fails(m, view, out)).collect();
        assert_eq!(got, [true, true, false, false, true, false], "{cases:?}");
    }

    #[test]
    fn a_miss_names_the_key_lines_that_differ_from_the_newest_stored_entry() {
        // no spec clause: tooling (D-X.191): a stored set keeps its key text; a later miss names, per class, the
        // lines only one side has, against the entry used last.
        let old = "magic\nhost checker aaa\nhost tool cc 111\ntree file a.rs 1\ntree file b.rs 2\n";
        let new = "magic\nhost checker bbb\nhost tool cc 111\ntree file a.rs 1\ntree file c.rs 3\n";
        assert_eq!(key_change(old, old), "");
        let want = "host 2 line(s) (stored checker, now checker); tree 2 line(s) (stored file b.rs, now file c.rs)";
        assert_eq!(key_change(old, new), want);
        let envs_old = "host env LANG=None\nhost env PATH=Some(\"/a b\")\n";
        let envs_new = "host env LANG=Some(\"C x\")\nhost env PATH=Some(\"/a b\")\n";
        assert_eq!(key_change(envs_old, envs_new), "host 2 line(s) (stored env LANG, now env LANG)");
        let f = fx("keytext");
        let release = f.root.join("staged");
        fs::create_dir_all(&release).unwrap();
        let sets = |text: &str| Sets {
            dir: f.root.join(DIR).join("sets"),
            key: sha256_text(text).unwrap(),
            text: text.into(),
            test: f.root.join(crate::so::TEST_DIR),
        };
        assert_eq!(sets(new).against_newest(), "", "no entry kept a text");
        for (text, n) in [("magic\nhost checker zzz\n", "1"), (old, "2")] {
            let e = f.root.join(DIR).join("sets").join(sha256_text(text).unwrap());
            fs::create_dir_all(&e).unwrap();
            fs::write(e.join(KEY_TEXT), text).unwrap();
            fs::write(e.join("stamp"), n).unwrap();
        }
        let line = sets(new).against_newest();
        let head = format!("; against the newest stored entry {}: host 2", sha256_text(old).unwrap());
        assert!(line.starts_with(&head), "{line}");
    }
}
