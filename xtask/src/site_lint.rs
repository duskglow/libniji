//! The compiler-resolved site lints (`tools/lints/<name>`, dylint late lints): a check whose sites are uses of a
//! definition reads them from the compiler's name resolution, not from the text, so an alias, a re-export, a function
//! pointer or a macro body cannot hide one. Each site is one warning of the lint whose message is a tab-separated
//! record; this module runs the lint and returns the records. `measure-sites` (xtask/src/waste.rs) is the first user.
//!
//! The lint runs once per configuration a product builds the crate with (the default features, then each product
//! manifest's features for it: [`configurations`]), so code only a product compiles (the process start-up) is seen;
//! the result is the union of the runs, a site found by two runs counted once. Code no configuration compiles (a
//! `#[cfg(test)]` item, the self-test build's code, the false arm of `if cfg!(..)`) has no site.
//!
//! The result is stored under a key over its inputs ([`key`]: the crate's own sources and manifest, the lint's crate,
//! the product manifests, `Cargo.lock` and the cargo-dylint version), so a change elsewhere pays nothing;
//! `NIJI_SITE_LINT_CACHE=0` always runs the lint, the CI train (`NIJI_TRAIN`) too. A change elsewhere cannot add or
//! remove a use of the crate's own definition without changing the crate's sources (nothing else can name it).
//! The lint's build directory is keyed on the lint's own sources (`target/site-lint/build-<key>`), so a changed lint
//! never replays the warnings cargo kept from the old one.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

/// One site lint.
pub(crate) struct Lint {
    /// The lint's crate, repo-relative.
    pub dir: &'static str,
    /// The package the lint runs on, and its directory.
    pub package: &'static str,
    pub package_dir: &'static str,
    /// The first field of the lint's records.
    pub record: &'static str,
}

/// The measure-sites lint: the uses of `niji-boundary`'s unbounded readers.
pub(crate) const MEASURE_SITES: Lint = Lint { dir: "tools/lints/measure_sites", package: "niji-boundary", package_dir: "crates/boundary", record: "measure-site" };

/// The cargo-dylint release the lints are built and run with (docs/toolchain.md, "Site lints").
pub(crate) const DYLINT_VERSION: &str = "6.5.0";
const INSTALL: &str = "cargo install --locked cargo-dylint@6.5.0 dylint-link@6.5.0";
const STORE: &str = "target/site-lint";
const MAGIC: &str = "niji site lint 1";

/// One record: where the warning points (file repo-relative, line), and the record's fields after its kind.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Record {
    pub file: String,
    pub line: usize,
    pub fields: Vec<String>,
}

/// The `cargo check` arguments of each configuration: the default features first, then the features each product
/// manifest gives `package` (its `package = { ... features = [..] }` dependency line), each set once.
pub(crate) fn configurations(root: &Path, package: &str) -> Vec<Vec<String>> {
    let mut out: Vec<Vec<String>> = vec![vec![]];
    let builds = [&crate::so::LIBC_BUILD, &crate::so::LIBM_BUILD, &crate::so::LIBRESOLV_BUILD, &crate::so::LD_BUILD, &crate::so::LDCONFIG_BUILD, &crate::so::LOCALEDEF_BUILD];
    for b in builds {
        let text = std::fs::read_to_string(root.join(b.manifest)).unwrap_or_default();
        if let Some(args) = dependency_features(&text, package) {
            if !out.contains(&args) {
                out.push(args);
            }
        }
    }
    out
}

/// The `cargo check` feature arguments of the dependency line `name = { ... }` of a manifest, if it has one.
pub(crate) fn dependency_features(manifest: &str, name: &str) -> Option<Vec<String>> {
    let line = manifest.lines().find(|l| l.split('=').next().is_some_and(|k| k.trim() == name) && l.contains('{'))?;
    let mut args = Vec::new();
    if line.replace(' ', "").contains("default-features=false") {
        args.push("--no-default-features".to_string());
    }
    let compact = line.replace(' ', "");
    if let Some(list) = compact.split_once("features=[").and_then(|(_, r)| r.split_once(']')).map(|(l, _)| l) {
        let feats: Vec<&str> = list.split(',').map(|f| f.trim().trim_matches('"')).filter(|f| !f.is_empty()).collect();
        if !feats.is_empty() {
            args.push("--features".to_string());
            args.push(feats.join(","));
        }
    }
    Some(args)
}

/// The repo-relative files under `dir` (recursively; `skip`: directory names left out).
fn files_under(root: &Path, dir: &str, skip: &[&str], out: &mut Vec<String>) -> Result<(), String> {
    let mut entries: Vec<PathBuf> = std::fs::read_dir(root.join(dir)).map_err(|e| format!("{dir}: {e}"))?.filter_map(|e| e.ok().map(|e| e.path())).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        let rel = format!("{dir}/{name}");
        if p.is_dir() {
            if !skip.contains(&name.as_str()) {
                files_under(root, &rel, skip, out)?;
            }
        } else {
            out.push(rel);
        }
    }
    Ok(())
}

fn dylint_version(cargo: &str) -> Result<String, String> {
    let o = Command::new(cargo).args(["dylint", "--version"]).output().map_err(|e| format!("cannot run {cargo} dylint: {e}"))?;
    let v = String::from_utf8_lossy(&o.stdout).trim().to_string();
    if !o.status.success() || !v.ends_with(DYLINT_VERSION) {
        return Err(format!("cargo-dylint {DYLINT_VERSION} is needed (found: {}); install it: {INSTALL}", if v.is_empty() { "none" } else { &v }));
    }
    Ok(v)
}

/// The key of the lint's own sources (its build directory), and of a stored result (the lint, the package's
/// sources and manifest, the product manifests, the lock file and the tool).
pub(crate) fn key(root: &Path, lint: &Lint, tool: &str) -> Result<(String, String), String> {
    let mut lint_files = Vec::new();
    files_under(root, lint.dir, &["target"], &mut lint_files)?;
    let sums = crate::sha256::sha256_files(root, &lint_files)?;
    let lint_lines: Vec<String> = lint_files.iter().zip(&sums).map(|(f, s)| format!("{f} {s}")).collect();
    let lint_key = crate::sha256::sha256_text(&format!("{}\n{tool}", lint_lines.join("\n")))?;
    let mut files = Vec::new();
    files_under(root, lint.package_dir, &["tests", "examples", "benches"], &mut files)?;
    files.extend(["Cargo.lock", "Cargo.toml"].map(String::from));
    let builds = [&crate::so::LIBC_BUILD, &crate::so::LIBM_BUILD, &crate::so::LIBRESOLV_BUILD, &crate::so::LD_BUILD, &crate::so::LDCONFIG_BUILD, &crate::so::LOCALEDEF_BUILD];
    files.extend(builds.iter().map(|b| b.manifest.to_string()));
    let sums = crate::sha256::sha256_files(root, &files)?;
    let lines: Vec<String> = files.iter().zip(&sums).map(|(f, s)| format!("{f} {s}")).collect();
    let all = crate::sha256::sha256_text(&format!("{lint_key}\n{}", lines.join("\n")))?;
    Ok((lint_key, all))
}

/// The records of one `cargo check --message-format=short` output: the lines `file:line:col: warning: <record>|...`.
pub(crate) fn parse_short(out: &str, record: &str, root: &Path) -> Vec<Record> {
    let tag = format!(": warning: {record}|");
    let root = format!("{}/", root.display());
    out.lines()
        .filter_map(|l| {
            let (at, rest) = l.split_once(&tag)?;
            let mut it = at.rsplitn(3, ':');
            let _col = it.next()?;
            let line = it.next()?.parse().ok()?;
            let file = it.next()?;
            let file = file.strip_prefix(&root).unwrap_or(file).to_string();
            Some(Record { file, line, fields: rest.split('|').map(str::to_string).collect() })
        })
        .collect()
}

fn read_store(path: &Path, key: &str) -> Option<Vec<String>> {
    let text = std::fs::read_to_string(path).ok()?;
    let (body, sum) = text.strip_suffix('\n')?.rsplit_once("\nsum ")?;
    if crate::sha256::sha256_text(body).ok()? != sum {
        return None;
    }
    let mut it = body.lines();
    if it.next()? != MAGIC || it.next()? != format!("key {key}") {
        return None;
    }
    Some(it.map(str::to_string).collect())
}

fn write_store(path: &Path, key: &str, lines: &[String]) -> Result<(), String> {
    let body = format!("{MAGIC}\nkey {key}\n{}", lines.join("\n"));
    let sum = crate::sha256::sha256_text(&body)?;
    let dir = path.parent().ok_or("no directory")?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let tmp = dir.join(format!(".{key}.{}", std::process::id()));
    std::fs::write(&tmp, format!("{body}\nsum {sum}\n")).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

fn to_line(r: &Record) -> String {
    format!("{}\t{}\t{}", r.file, r.line, r.fields.join("\t"))
}

fn from_line(l: &str) -> Option<Record> {
    let mut it = l.split('\t');
    let file = it.next()?.to_string();
    let line = it.next()?.parse().ok()?;
    Some(Record { file, line, fields: it.map(str::to_string).collect() })
}

/// One run of the lint on `lint.package` of the workspace at `workdir`, in one configuration (`config`: the
/// `cargo check` feature arguments), built in `build`.
fn run(cargo: &str, workdir: &Path, lint_dir: &Path, lint: &Lint, config: &[String], build: &Path) -> Result<Vec<Record>, String> {
    let name = lint.dir.rsplit('/').next().unwrap_or(lint.dir);
    let mut cmd = Command::new(cargo);
    cmd.current_dir(workdir).env("CARGO_TARGET_DIR", build).arg("dylint").arg("--path").arg(lint_dir).args(["-p", lint.package, "--", "--message-format=short"]).args(config);
    let o = cmd.output().map_err(|e| format!("cannot run {cargo} dylint: {e}"))?;
    let err = String::from_utf8_lossy(&o.stderr);
    if !o.status.success() {
        let tail: Vec<&str> = err.lines().filter(|l| l.starts_with("error")).take(4).collect();
        return Err(format!("{name} lint ({}): {} {}", if config.is_empty() { "default features".to_string() } else { config.join(" ") }, o.status, tail.join(" | ")));
    }
    // cargo writes the warnings to stderr in the short format.
    Ok(parse_short(&format!("{}\n{err}", String::from_utf8_lossy(&o.stdout)), lint.record, workdir))
}

/// The lint's records over every configuration (stored, or run now), and whether they came from the store.
pub(crate) fn records(root: &Path, lint: &Lint) -> Result<(Vec<Record>, bool), String> {
    let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
    let tool = dylint_version(&cargo)?;
    let (lint_key, key) = key(root, lint, &tool)?;
    let name = lint.dir.rsplit('/').next().unwrap_or(lint.dir);
    // One file per key, so a change undone finds its result again.
    let store = root.join(STORE).join(format!("{name}.{}.result", &key[..16]));
    let cached = std::env::var("NIJI_SITE_LINT_CACHE").map_or(true, |v| v != "0") && std::env::var_os("NIJI_TRAIN").is_none();
    if cached {
        if let Some(lines) = read_store(&store, &key) {
            return lines.iter().map(|l| from_line(l).ok_or_else(|| format!("{}: a bad line: {l}", store.display()))).collect::<Result<Vec<_>, _>>().map(|r| (r, true));
        }
    }
    let build = root.join(STORE).join(format!("build-{}", &lint_key[..16]));
    // Builds of an older lint: their kept warnings are the old lint's.
    if let Ok(rd) = std::fs::read_dir(root.join(STORE)) {
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() && p != build && p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("build-")) {
                let _ = std::fs::remove_dir_all(&p);
            }
        }
    }
    let mut all = BTreeSet::new();
    for config in configurations(root, lint.package) {
        all.extend(run(&cargo, root, &root.join(lint.dir), lint, &config, &build)?);
    }
    let out: Vec<Record> = all.into_iter().collect();
    write_store(&store, &key, &out.iter().map(to_line).collect::<Vec<_>>())?;
    Ok((out, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    // No spec clause: the configurations are the default and each product's features for the package, once each.
    #[test]
    fn a_product_manifest_names_its_configuration() {
        let m = "[dependencies]\nniji-boundary = { path = \"../boundary\", default-features = false, features = [\"libm\"] }\nniji-core = { path = \"../core\" }\n";
        assert_eq!(dependency_features(m, "niji-boundary"), Some(vec!["--no-default-features".into(), "--features".into(), "libm".into()]));
        assert_eq!(dependency_features("niji-boundary = { path = \".\", features = [\"a\", \"b\"] }\n", "niji-boundary"), Some(vec!["--features".into(), "a,b".into()]));
        assert_eq!(dependency_features("niji-boundary-x = { path = \".\" }\n", "niji-boundary"), None);
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let configs = configurations(&root, "niji-boundary");
        assert_eq!(configs[0], Vec::<String>::new(), "the default configuration first");
        assert!(configs.contains(&vec!["--features".to_string(), "runtime".to_string()]), "libc-so's configuration (the start-up paths): {configs:?}");
        assert_eq!(configs.len(), configs.iter().collect::<BTreeSet<_>>().len(), "each configuration once");
    }

    // No spec clause: a record is read from the short format, the file made repo-relative; other warnings are not one.
    /// The fixture's sites: (file, line, function, export, kind).
    const FIXTURE_SITES: &[(&str, usize, &str, &str, &str)] = &[
        ("strz.rs", 16, "composed", "-", "strz"),
        ("uses.rs", 3, "strspn", "strspn", "strz"),
        ("uses.rs", 7, "inner", "strspn", "wcsz"),
        ("uses.rs", 8, "strspn", "strspn", "strz::len"),
        ("uses.rs", 12, "helper", "-", "strz_mut"),
        ("uses.rs", 13, "helper", "-", "strz_opt"),
        ("uses.rs", 20, "alias", "-", "strz"),
        ("uses.rs", 23, "pointer", "-", "strz"),
        ("uses.rs", 28, "made_a", "-", "strz"),
        ("uses.rs", 28, "made_b", "-", "strz"),
        ("uses.rs", 30, "methods", "-", "text_at"),
        ("uses.rs", 31, "methods", "-", "text_at"),
        ("uses.rs", 34, "closure", "-", "strz"),
        ("uses.rs", 41, "a", "-", "strz"),
        ("uses.rs", 43, "a", "-", "wcsz"),
        ("uses.rs", 44, "a", "-", "strz"),
        ("uses.rs", 45, "a", "-", "strz"),
        ("uses.rs", 53, "c", "-", "strz"),
        ("uses.rs", 60, "f", "-", "strz"),
        ("uses.rs", 64, "method", "-", "strz"),
    ];

    // No spec clause: the lint finds a use by what it resolves to. Each line of tools/lints/measure_sites/fixture/uses.rs
    // is a site or not: a call, a `use .. as` alias, a function pointer, each function a macro body generates, a
    // method through the trait or the type, a closure (its function's); attributed to the innermost `fn` and the
    // innermost `extern "C" fn`. Not a site: a comment, a string, a bounded reader, a local function of the same
    // name, code no configuration compiles (`#[cfg(test)]`, `#[cfg(feature = "selftest")]`, an `any(..)` of options
    // no configuration sets) and the arm of a false `if cfg!(..)`; its `else`, its negation, a condition with more
    // than the `cfg!` and `cfg_attr` are compiled code.
    #[test]
    fn the_lint_finds_uses_by_resolution() {
        let cargo = std::env::var("CARGO").unwrap_or_else(|_| "cargo".into());
        if let Err(why) = dylint_version(&cargo) {
            println!("SKIP the_lint_finds_uses_by_resolution: {why}");
            return;
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let (lint_key, _) = key(&root, &MEASURE_SITES, "fixture").expect("lint key");
        let build = root.join(STORE).join(format!("fixture-{}", &lint_key[..16]));
        let fixture = root.join(MEASURE_SITES.dir).join("fixture");
        let got = run(&cargo, &fixture, &root.join(MEASURE_SITES.dir), &MEASURE_SITES, &[], &build).expect("lint run");
        let got: BTreeSet<(String, usize, String, String, String)> = got.into_iter().map(|r| (r.file, r.line, r.fields[0].clone(), r.fields[1].clone(), r.fields[2].clone())).collect();
        let want: BTreeSet<(String, usize, String, String, String)> = FIXTURE_SITES.iter().map(|(f, l, func, e, k)| (f.to_string(), *l, func.to_string(), e.to_string(), k.to_string())).collect();
        assert_eq!(got, want);
    }

    #[test]
    fn records_are_read_from_the_short_format() {
        let root = Path::new("/w/r");
        let out = "/w/r/crates/boundary/src/a.rs:12:5: warning: measure-site|f|-|strz|x.rs:1:1: 1:5\ncrates/boundary/src/b.rs:3:1: warning: unused import\nwarning: measure-site|no location\n";
        assert_eq!(parse_short(out, "measure-site", root), vec![Record { file: "crates/boundary/src/a.rs".into(), line: 12, fields: vec!["f".into(), "-".into(), "strz".into(), "x.rs:1:1: 1:5".into()] }]);
        let r = &parse_short(out, "measure-site", root)[0];
        assert_eq!(from_line(&to_line(r)).as_ref(), Some(r));
    }
}
