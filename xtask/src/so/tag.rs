//! The build tag: the source hash a product carries and the files it must cover.

use super::*;

/// The build tag `ld.so` and `libc.so.6` both carry (L14-10, D-27.22; linked in as [`tag_object`], BUILD-TAG-NARROW):
/// FNV-1a 64 over the product sources ([`tag_covers`]: `Cargo.lock`, `csys/`, `include/`, the product workspace's
/// manifest and lock, and the crates a product build compiles without their `tests/`, `benches/` and `examples/`;
/// paths sorted, each path then its bytes), so products built from different sources refuse each other, in a git
/// checkout or a synced copy alike.
///
/// CI-INSTR-REBUILDS (D-27.78): the hash used to cover all of `crates/`, so a change to a test file, a bench or a
/// crate no product compiles changed the tag, and with it every release library (the tag is an input of
/// `niji-boundary` and `niji-ld`, which everything else builds on): 7 to 8 minutes of cargo on the Zen 1 host for
/// products that came out the same. [`check_tag_covers`] holds the narrower set to what the builds read: after each
/// product build, every source file cargo's dep-info names must be one the hash covers, or the build fails.
///
/// BUILD-TAG-NARROW: the tag is no longer a compile input of any crate. It is assembled into an object
/// ([`tag_object`]) that the links of `libc.so.6`, `ld.so` and the freestanding programs take, so a source change
/// rebuilds only the crates that compile the changed file and their dependants, and a tag change alone relinks.
///
/// PLANTS-BUILD-2: a `cargo xtask plants` run sets [`PLANTS_TAG_ENV`] for every command it runs in its copy, so the
/// baseline and every mutant of one run build with that one constant tag. (Until BUILD-TAG-NARROW the tag was an
/// input of `niji-boundary` and `niji-ld`, so a changing hash rebuilt boundary in every product target directory
/// for a mutant that did not touch it.) Products outside a plants copy never see the variable: they keep the
/// hash. The ld.so start-up check (D-27.22) is unchanged: both products of one plants build carry the same tag.
pub(super) fn build_tag(root: &Path) -> String {
    tag_or_hash(root, std::env::var(PLANTS_TAG_ENV).ok().as_deref())
}

/// The environment variable a plants run sets to give its copy's builds one constant tag ([`build_tag`]).
pub(crate) const PLANTS_TAG_ENV: &str = "NIJI_PLANTS_BUILD_TAG";

/// `fixed` (non-empty) as the tag, else [`source_hash_tag`] of `root`.
pub(super) fn tag_or_hash(root: &Path, fixed: Option<&str>) -> String {
    match fixed {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => source_hash_tag(root),
    }
}

/// The hash tag of the product sources under `root`.
pub(super) fn source_hash_tag(root: &Path) -> String {
    fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if p.file_name().is_some_and(|n| n != "target") {
                    walk(&p, out);
                }
            } else {
                out.push(p);
            }
        }
    }
    let crates = product_crates(root);
    let mut files = vec![root.join("Cargo.lock")];
    files.extend(TAG_DATA_FILES.iter().map(|f| root.join(f)).filter(|f| f.is_file()));
    for d in ["crates", "csys", "include"] {
        walk(&root.join(d), &mut files);
    }
    files.retain(|f| f.strip_prefix(root).is_ok_and(|rel| tag_covers(rel, &crates)));
    files.sort();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut eat = |bytes: &[u8]| {
        for &b in bytes {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for f in &files {
        eat(f.strip_prefix(root).unwrap_or(f).to_string_lossy().as_bytes());
        eat(&fs::read(f).unwrap_or_default());
    }
    format!("src-{h:016x}")
}

/// The directories of a crate that a library build never reads: cargo compiles them only for `cargo test`,
/// `cargo bench` and `cargo run --example` (CI-INSTR-REBUILDS).
pub(super) const TAG_SKIPPED_DIRS: &[&str] = &["tests", "benches", "examples"];

/// The files outside `crates/`, `csys/` and `include/` that a product crate's source reads at compile time
/// (`include_bytes!`): niji-core's iconv alias table. [`check_tag_covers`] fails a build that reads another one.
pub(super) const TAG_DATA_FILES: &[&str] = &["spec/encoding/iconv-aliases.tsv"];

/// Whether [`source_hash_tag`] covers `rel` (a path relative to the workspace root, a file or a directory a build
/// script watches): `Cargo.lock`, the [`TAG_DATA_FILES`], anything under `csys/` or `include/`, the product
/// workspace's `crates/Cargo.toml` and `crates/Cargo.lock`, and anything in a crate of `crates` ([`product_crates`])
/// outside its [`TAG_SKIPPED_DIRS`].
pub(crate) fn tag_covers(rel: &Path, crates: &BTreeSet<String>) -> bool {
    if TAG_DATA_FILES.iter().any(|f| rel == Path::new(f)) {
        return true;
    }
    let parts: Vec<&str> = rel.components().filter_map(|c| c.as_os_str().to_str()).collect();
    match parts.as_slice() {
        ["Cargo.lock"] | ["crates", "Cargo.toml" | "Cargo.lock"] => true,
        ["csys" | "include", ..] => true,
        ["crates", c, rest @ ..] => crates.contains(*c) && !(rest.len() > 1 && TAG_SKIPPED_DIRS.contains(&rest[0])),
        _ => false,
    }
}

/// `p` with its `.` and `..` components resolved lexically (a build script names `crates/boundary/../../csys`).
pub(super) fn lexical(p: &Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The `crates/` directory names a product build compiles: the product crates (the manifests of [`LIBC_BUILD`],
/// [`LIBM_BUILD`], [`LIBRESOLV_BUILD`], [`LD_BUILD`], [`LDCONFIG_BUILD`] and [`LOCALEDEF_BUILD`]) and, transitively, each path dependency
/// of theirs in a `[dependencies]` or `[build-dependencies]` table (a target's own tables too), a `workspace = true`
/// one looked up in the main workspace's `[workspace.dependencies]`. Never a `[dev-dependencies]` entry: a library
/// build does not compile those. A manifest read wrongly here cannot pass unnoticed: [`check_tag_covers`] fails the
/// build when a file it compiled lies outside the set.
pub(crate) fn product_crates(root: &Path) -> BTreeSet<String> {
    let ws: BTreeMap<String, String> = manifest_deps(&fs::read_to_string(root.join("Cargo.toml")).unwrap_or_default(), true).into_iter().filter_map(|(n, p)| Some((n, p?))).collect();
    let mut todo: Vec<String> = [&LIBC_BUILD, &LIBM_BUILD, &LIBRESOLV_BUILD, &LD_BUILD, &LDCONFIG_BUILD, &LOCALEDEF_BUILD].iter().filter_map(|b| Some(b.manifest.strip_prefix("crates/")?.strip_suffix("/Cargo.toml")?.to_string())).collect();
    let mut seen = BTreeSet::new();
    while let Some(c) = todo.pop() {
        if !seen.insert(c.clone()) {
            continue;
        }
        let Ok(text) = fs::read_to_string(root.join("crates").join(&c).join("Cargo.toml")) else { continue };
        for (name, path) in manifest_deps(&text, false) {
            let target = match path {
                Some(p) => lexical(&Path::new("crates").join(&c).join(p)),
                None => match ws.get(&name) {
                    Some(p) => lexical(Path::new(p)),
                    None => continue,
                },
            };
            let parts: Vec<&str> = target.components().filter_map(|x| x.as_os_str().to_str()).collect();
            if let ["crates", dep, ..] = parts.as_slice() {
                todo.push(dep.to_string());
            }
        }
    }
    seen
}

/// The path and workspace dependencies of a manifest: `(name, Some(path))` for `path = "..."`, `(name, None)` for
/// `workspace = true`; registry dependencies are left out (`Cargo.lock` covers them). `workspace`: read the
/// `[workspace.dependencies]` table (the main manifest) instead of the package's `[dependencies]`,
/// `[build-dependencies]` and `[target.<cfg>.…]` tables; `[dev-dependencies]` never.
pub(super) fn manifest_deps(text: &str, workspace: bool) -> Vec<(String, Option<String>)> {
    /// `Some(None)`: a table of dependencies, one per line; `Some(Some(name))`: the table of one dependency.
    fn table(header: &str, workspace: bool) -> Option<Option<String>> {
        let kinds: &[&str] = if workspace { &["workspace.dependencies"] } else { &["dependencies", "build-dependencies"] };
        for k in kinds {
            let whole = header == *k || (!workspace && header.ends_with(&format!(".{k}")));
            if whole {
                return Some(None);
            }
            if let Some(i) = header.rfind(&format!("{k}.")) {
                let before = &header[..i];
                if (before.is_empty() || (!workspace && before.ends_with('.'))) && !header[i + k.len() + 1..].is_empty() {
                    return Some(Some(header[i + k.len() + 1..].trim_matches('"').to_string()));
                }
            }
        }
        None
    }
    /// `path = "..."` and `workspace = true` among `key = value` pairs.
    fn fields(pairs: &str) -> (Option<String>, bool) {
        let (mut path, mut ws) = (None, false);
        for part in pairs.split(',') {
            if let Some((k, v)) = part.split_once('=') {
                match k.trim() {
                    "path" => path = Some(v.trim().trim_matches('"').to_string()),
                    "workspace" => ws = v.trim() == "true",
                    _ => {}
                }
            }
        }
        (path, ws)
    }
    let mut out = Vec::new();
    let mut current: Option<Option<String>> = None;
    let mut one = (None, false);
    let flush = |current: &Option<Option<String>>, one: &(Option<String>, bool), out: &mut Vec<(String, Option<String>)>| {
        if let Some(Some(name)) = current
            && (one.0.is_some() || one.1) {
                out.push((name.clone(), one.0.clone()));
            }
    };
    for raw in text.lines() {
        let line = raw.split(" #").next().unwrap_or("").trim();
        if line.starts_with('#') || line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            flush(&current, &one, &mut out);
            one = (None, false);
            current = table(line.trim_matches(|c| c == '[' || c == ']').trim(), workspace);
            continue;
        }
        match &current {
            Some(None) => {
                if let Some((k, v)) = line.split_once('=') {
                    let (path, ws) = fields(v.trim().trim_start_matches('{').trim_end_matches('}'));
                    if path.is_some() || ws {
                        out.push((k.trim().trim_matches('"').to_string(), path));
                    }
                }
            }
            Some(Some(_)) => {
                let (path, ws) = fields(line);
                one = (path.or(one.0), ws || one.1);
            }
            None => {}
        }
    }
    flush(&current, &one, &mut out);
    out
}

/// The paths a cargo dep-info file (`<archive stem>.d`) names as the inputs of its first rule.
pub(super) fn depinfo_paths(text: &str) -> Vec<std::path::PathBuf> {
    let Some((_, deps)) = text.lines().next().and_then(|l| l.split_once(": ")) else { return Vec::new() };
    let (mut out, mut cur, mut esc) = (Vec::new(), String::new(), false);
    for ch in deps.chars() {
        match (esc, ch) {
            (false, '\\') => esc = true,
            (false, ' ') => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur).into());
                }
            }
            (_, c) => {
                cur.push(c);
                esc = false;
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur.into());
    }
    out
}

/// CI-INSTR-REBUILDS (D-27.78): after `build`'s cargo run, every file inside the workspace that the build read
/// (cargo's dep-info for the archive, and the absolute paths its build scripts watch) must be one the build tag
/// covers ([`tag_covers`]). A product source the hash missed would let two builds from different sources carry one
/// tag, so it fails the build, naming the files.
pub(super) fn check_tag_covers(root: &Path, build: &ProductBuild, product: &Path, profile: Profile) -> Result<(), String> {
    let dir = build.target_dir(product).join(profile.name());
    let info = dir.join(format!("{}.d", build.archive.strip_suffix(".a").unwrap_or(build.archive)));
    let text = fs::read_to_string(&info).map_err(|e| format!("{}: {e} (the dep-info the build-tag check reads)", info.display()))?;
    let mut paths = depinfo_paths(&text);
    for e in fs::read_dir(dir.join("build")).into_iter().flatten().flatten() {
        for l in fs::read_to_string(e.path().join("output")).unwrap_or_default().lines() {
            if let Some(p) = l.strip_prefix("cargo:rerun-if-changed=").or_else(|| l.strip_prefix("cargo::rerun-if-changed="))
                && Path::new(p).is_absolute() {
                    paths.push(p.into());
                }
        }
    }
    missed_by_tag(root, &paths).map_or(Ok(()), |m| Err(format!("so: {} read {m}, which the build tag does not cover (NIJI_BUILD_TAG, D-27.78): extend `tag_covers` in xtask/src/so.rs", build.manifest)))?;
    check_boundary_watch(&dir.join("build"))
}

// The compiler's dependency-output parser `crates/boundary/build.rs` uses (one copy for both).
include!("../../../crates/boundary/csys_deps.rs");

/// PRODUCT-BUILD-BOUNDARY-ONCE: niji-boundary's build script in `build` (a cargo target directory's `<profile>/build`)
/// watches what it compiles, so that a csys/ file it does not compile (a utility, a start file) leaves the crate
/// built and a file it compiles rebuilds it: it watches the sources' directory `csys/src`, not all of `csys/`, and
/// every file outside `csys/src` that its compiles read (their dependency output, `out/csys_*.d`). Each run of the
/// script that left dependency output is checked; a run of an older script (none) is not.
pub(super) fn check_boundary_watch(build: &Path) -> Result<(), String> {
    for e in fs::read_dir(build).into_iter().flatten().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("niji-boundary-")) {
        let deps: Vec<PathBuf> = fs::read_dir(e.path().join("out")).into_iter().flatten().flatten().map(|d| d.path()).filter(|p| p.extension().is_some_and(|x| x == "d")).collect();
        if deps.is_empty() {
            continue;
        }
        let output = e.path().join("output");
        let text = fs::read_to_string(&output).map_err(|err| format!("{}: {err}", output.display()))?;
        let watched: BTreeSet<PathBuf> = text.lines().filter_map(|l| l.strip_prefix("cargo:rerun-if-changed=").or_else(|| l.strip_prefix("cargo::rerun-if-changed="))).map(|p| lexical(Path::new(p))).collect();
        let Some(src) = watched.iter().find(|p| p.ends_with("csys/src")).cloned() else {
            return Err(format!("so: {} does not watch csys/src: a changed or added C source would leave niji-boundary built (PRODUCT-BUILD-BOUNDARY-ONCE)", output.display()));
        };
        if let Some(p) = watched.iter().find(|p| p.ends_with("csys")) {
            return Err(format!("so: {} watches all of {}: a change to a csys/ file it does not compile rebuilds niji-boundary in every product build (PRODUCT-BUILD-BOUNDARY-ONCE)", output.display(), p.display()));
        }
        let mut missed = BTreeSet::new();
        for d in &deps {
            let text = fs::read_to_string(d).map_err(|err| format!("{}: {err}", d.display()))?;
            missed.extend(depfile_paths(&text).iter().map(|p| lexical(p)).filter(|p| !p.starts_with(&src) && !watched.contains(p)));
        }
        if let Some(first) = missed.first() {
            return Err(format!("so: {} does not watch {} file(s) its compiles read (first {}): a change to them would leave niji-boundary built (PRODUCT-BUILD-BOUNDARY-ONCE)", output.display(), missed.len(), first.display()));
        }
    }
    Ok(())
}

/// The files of `paths` inside `root` (outside `target/`) that [`tag_covers`] leaves out, comma-separated; `None`
/// when there are none.
pub(super) fn missed_by_tag(root: &Path, paths: &[std::path::PathBuf]) -> Option<String> {
    let crates = product_crates(root);
    let roots = [root.to_path_buf(), root.canonicalize().unwrap_or_else(|_| root.to_path_buf())];
    let missed: BTreeSet<String> = paths
        .iter()
        .filter_map(|p| {
            let p = lexical(p);
            let rel = roots.iter().find_map(|r| p.strip_prefix(r).ok())?;
            (!rel.starts_with("target") && !tag_covers(rel, &crates)).then(|| rel.display().to_string())
        })
        .collect();
    (!missed.is_empty()).then(|| missed.into_iter().collect::<Vec<_>>().join(", "))
}
