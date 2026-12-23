//! `cargo xtask safe-statics`: every `safe static` in the product sources names a real object (D-X.230).
//!
//! `safe` on an extern static tells the compiler that reading it is sound, so a read of it compiles in safe code.
//! That holds only when the symbol is an object with storage of the declared type's size. A label, a `--defsym` or
//! a linker-script symbol is an address with no object behind it (it may be unmapped, non-canonical or code): such
//! a marker must be declared without `safe` and used only through `&raw const`, which is safe and reads nothing.
//!
//! The check reads every `safe static NAME: TYPE;` declaration in the product sources, the `crates/` Rust files the
//! product cache key covers ([`crate::so_cache::in_key`]; the crates' `tests/` directories and `target/` are no
//! product source and are not read). It takes the symbol from the `#[link_name]` if any, sizes `TYPE` from a table
//! ([`size_of`]; an unknown type is an error, never a skip) and requires, from the symbol tables
//! (`readelf -sW`), that the name is defined at least once and that every definition is an `OBJECT` (not `ABS`)
//! of exactly that size. Two readers: `cargo xtask static` compiles the csys sources that name a declared symbol
//! and the build tag object (no product needed); `cargo xtask so` checks the built `libc.a`, `libc.so.6` and
//! `ld.so`. `cargo xtask safe-statics <file>...` checks the files named.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// One `safe static` declaration.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Decl {
    /// `file:line`, relative to the root.
    pub at: String,
    /// The symbol: the `#[link_name]` if given, else the Rust name.
    pub sym: String,
    /// The declared type, as written.
    pub ty: String,
}

/// One definition of a symbol in a symbol table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Def {
    /// The file (and archive member) that defines it.
    pub at: String,
    /// `readelf`'s type column (`OBJECT`, `FUNC`, `NOTYPE`, ...).
    pub kind: String,
    pub size: u64,
    /// Its section index is `ABS`: an absolute address (`--defsym`, a linker script, `.set` to a number).
    pub abs: bool,
}

/// The constants an array length may name, with their values.
fn named_const(name: &str) -> Option<u64> {
    match name.rsplit("::").next()? {
        "TAG_LEN" => u64::try_from(niji_ld::start::private::TAG_LEN).ok(),
        _ => None,
    }
}

/// The size in bytes of a declared type: the scalars, the atomics and arrays of them. `Err` names a type the
/// table lacks (add it here; never guess a size).
pub(crate) fn size_of(ty: &str) -> Result<u64, String> {
    let t = ty.trim();
    if let Some(inner) = t.strip_prefix('[').and_then(|r| r.strip_suffix(']')) {
        let (elem, len) = inner.rsplit_once(';').ok_or_else(|| format!("`{t}`: an array type without `; N`"))?;
        let len = len.trim();
        let n = len.parse::<u64>().ok().or_else(|| named_const(len)).ok_or_else(|| format!("`{t}`: unknown array length `{len}` (add it to `named_const`)"))?;
        return Ok(size_of(elem)? * n);
    }
    let base = t.rsplit("::").next().unwrap_or(t);
    let base = base.split('<').next().unwrap_or(base).trim();
    Ok(match base {
        "u8" | "i8" | "bool" | "AtomicU8" | "AtomicI8" | "AtomicBool" => 1,
        "u16" | "i16" | "AtomicU16" | "AtomicI16" => 2,
        "u32" | "i32" | "f32" | "AtomicU32" | "AtomicI32" => 4,
        "u64" | "i64" | "f64" | "usize" | "isize" | "AtomicU64" | "AtomicI64" | "AtomicUsize" | "AtomicIsize" | "AtomicPtr" => 8,
        _ => return Err(format!("`{t}`: no size known for this type (add it to `safe_statics::size_of`)")),
    })
}

/// The string value of `#[link_name = "..."]` or Rust 2024 `#[unsafe(link_name = "...")]`, tolerant of whitespace.
fn link_name_attr(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("#[")?.trim_start();
    let (rest, wrapped) = match rest.strip_prefix("unsafe").and_then(|r| r.trim_start().strip_prefix('(')) {
        Some(r) => (r.trim_start(), true),
        None => (rest, false),
    };
    let rest = rest.strip_prefix("link_name")?.trim_start().strip_prefix('=')?.trim_start();
    let (val, mut tail) = rest.strip_prefix('"')?.split_once('"')?;
    tail = tail.trim_start();
    if wrapped {
        tail = tail.strip_prefix(')')?.trim_start();
    }
    let after = tail.strip_prefix(']')?.trim();
    (after.is_empty() || after.starts_with("//")).then_some(val)
}

/// The `safe static` declarations of one Rust source text (`file` names it in `Decl::at`).
pub(crate) fn decls_in(file: &str, text: &str) -> Result<Vec<Decl>, String> {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        let l = line.trim();
        if l.starts_with("//") {
            continue;
        }
        let Some(rest) = l.split_once("safe static ").map(|(_, r)| r) else { continue };
        let at = format!("{file}:{}", i + 1);
        let decl = rest.strip_suffix(';').ok_or_else(|| format!("{at}: a `safe static` declaration must fit on one line"))?;
        let (name, ty) = decl.split_once(':').ok_or_else(|| format!("{at}: no `: TYPE` in `{l}`"))?;
        // The attributes and doc comments right above it: `#[link_name = "..."]` or `#[unsafe(link_name = "...")]`.
        let mut sym = name.trim().to_string();
        for prev in lines[..i].iter().rev().map(|p| p.trim()) {
            if !(prev.starts_with("#[") || prev.starts_with("///") || prev.starts_with("//")) {
                break;
            }
            if let Some(v) = link_name_attr(prev) {
                sym = v.to_string();
            }
        }
        out.push(Decl { at, sym, ty: ty.trim().to_string() });
    }
    Ok(out)
}

/// Every `safe static` declaration under `crates/`, in the Rust sources the product cache key covers
/// ([`crate::so_cache::in_key`]): `cargo xtask so` runs this check, and a build that reads a file outside the key
/// stores no cache entry.
pub(crate) fn decls(root: &Path) -> Result<Vec<Decl>, String> {
    fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = fs::read_dir(dir) else { return };
        let mut es: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).collect();
        es.sort();
        for p in es {
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|e| e == "rs") {
                out.push(p);
            }
        }
    }
    let mut files = Vec::new();
    walk(&root.join("crates"), &mut files);
    let crates = crate::so::product_crates(root);
    let mut out = Vec::new();
    for f in files {
        let rel = f.strip_prefix(root).unwrap_or(&f).display().to_string();
        if !crate::so_cache::in_key(&rel, &crates) {
            continue;
        }
        let text = fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        out.extend(decls_in(&rel, &text)?);
    }
    Ok(out)
}

/// The defined symbols of `readelf -sW` output (`file` names the input), by name without a version suffix.
/// Undefined symbols are skipped; an archive's members name themselves in `Def::at`.
pub(crate) fn defs_in(file: &str, readelf: &str, out: &mut BTreeMap<String, Vec<Def>>) {
    let mut member = file.to_string();
    for line in readelf.lines() {
        if let Some(m) = line.strip_prefix("File: ") {
            member = m.trim().to_string();
            continue;
        }
        // `Num: Value Size Type Bind Vis Ndx Name`
        let f: Vec<&str> = line.split_whitespace().collect();
        if f.len() < 8 || !f[0].ends_with(':') || f[0].trim_end_matches(':').parse::<u64>().is_err() || f[6] == "UND" {
            continue;
        }
        let size = if let Some(h) = f[2].strip_prefix("0x") { u64::from_str_radix(h, 16).ok() } else { f[2].parse().ok() };
        let Some(size) = size else { continue };
        let name = f[7].split('@').next().unwrap_or(f[7]).to_string();
        out.entry(name).or_default().push(Def { at: member.clone(), kind: f[3].to_string(), size, abs: f[6] == "ABS" });
    }
}

/// The problems of `decls` against the definitions `defs`, one line each.
pub(crate) fn problems(decls: &[Decl], defs: &BTreeMap<String, Vec<Def>>) -> Vec<String> {
    let marker = "an address marker, not an object: declare it without `safe` and take its address with `&raw const`";
    let mut bad = Vec::new();
    for d in decls {
        let want = match size_of(&d.ty) {
            Ok(n) => n,
            Err(e) => {
                bad.push(format!("{}: `{}`: {e}", d.at, d.sym));
                continue;
            }
        };
        let Some(found) = defs.get(&d.sym).filter(|v| !v.is_empty()) else {
            bad.push(format!("{}: `safe static {}` names a symbol no object defines (a `--defsym` or linker-script symbol is {marker})", d.at, d.sym));
            continue;
        };
        for def in found {
            if def.abs {
                bad.push(format!("{}: `safe static {}` is an absolute symbol in {} (`--defsym`, linker script): {marker}", d.at, d.sym, def.at));
            } else if def.kind != "OBJECT" {
                bad.push(format!("{}: `safe static {}` is a {} of size {} in {}: {marker}", d.at, d.sym, def.kind, def.size, def.at));
            } else if def.size != want {
                bad.push(format!("{}: `safe static {}: {}` declares {want} bytes; the object in {} has {}", d.at, d.sym, d.ty, def.at, def.size));
            }
        }
    }
    bad
}

fn readelf(path: &Path) -> Result<String, String> {
    let o = crate::so::command("readelf").args(["-sW"]).arg(path).output().map_err(|e| format!("readelf: {e}"))?;
    if !o.status.success() {
        return Err(format!("readelf -sW {}: {}", path.display(), String::from_utf8_lossy(&o.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// `Ok` when every declaration is an object of its size in `files` (objects, archives or linked objects).
pub(crate) fn check_files(root: &Path, files: &[PathBuf]) -> Result<usize, String> {
    let ds = decls(root)?;
    let mut defs = BTreeMap::new();
    for f in files {
        defs_in(&f.display().to_string(), &readelf(f)?, &mut defs);
    }
    let bad = problems(&ds, &defs);
    if bad.is_empty() {
        Ok(ds.len())
    } else {
        Err(format!("safe-statics: {} of {} `safe static` declarations name no object of their size:\n  {}", bad.len(), ds.len(), bad.join("\n  ")))
    }
}

/// The csys sources compiled for the static reader: the assembly and adapter C files that mention a declared
/// symbol (a definition elsewhere, e.g. in Rust, is reported as missing: add its source here).
fn sources(root: &Path, ds: &[Decl]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for (dir, ext) in [("csys/src/machine", "S"), ("csys/src/adapter", "c")] {
        let mut es: Vec<PathBuf> = fs::read_dir(root.join(dir)).map_err(|e| format!("{dir}: {e}"))?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|e| e == ext)).collect();
        es.sort();
        for p in es {
            let text = fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()))?;
            if ds.iter().any(|d| text.contains(d.sym.as_str())) {
                out.push(p);
            }
        }
    }
    Ok(out)
}

/// `cargo xtask static`'s reader: the sources that define the declared symbols, compiled as the products compile
/// them for the exported build, and the build tag object.
pub fn static_check(root: &Path) -> Result<(), String> {
    let cc = std::env::var("CC").unwrap_or_else(|_| "cc".into());
    let ds = decls(root)?;
    let dir = std::env::temp_dir().join(format!("niji-safe-statics-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| format!("safe-statics: {}: {e}", dir.display()))?;
    let res = (|| {
        let mut objs = Vec::new();
        for src in sources(root, &ds)? {
            let stem = src.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let obj = dir.join(format!("{stem}.o"));
            let o = crate::so::command(&cc)
                .args(["-c", "-O2", "-fPIC", "-DNIJI_EXPORT", "-DNIJI_RUNTIME"])
                .arg("-I")
                .arg(root.join("csys/include"))
                .arg(&src)
                .arg("-o")
                .arg(&obj)
                .output()
                .map_err(|e| format!("{cc}: {e}"))?;
            if !o.status.success() {
                return Err(format!("safe-statics: compiling {}: {}", src.display(), String::from_utf8_lossy(&o.stderr).trim()));
            }
            objs.push(obj);
        }
        objs.push(crate::so::tag_object(&cc, &dir, "tag", ".rodata", "safe-statics")?);
        check_files(root, &objs)
    })();
    let _ = fs::remove_dir_all(&dir);
    let n = res?;
    println!("safe-statics: {n} `safe static` declarations name objects of their size");
    Ok(())
}

/// `cargo xtask so`'s reader: the built `libc.a`, `libc.so.6` and `ld.so` in `release`.
pub fn check_products(root: &Path, release: &Path) -> Result<(), String> {
    use niji_ld::arch::Arch as _;
    let files: Vec<PathBuf> = ["libc.a", "libc.so.6", niji_ld::arch::Native::INTERP].iter().map(|n| release.join(n)).collect();
    let n = check_files(root, &files)?;
    println!("so: safe-statics: {n} `safe static` declarations name objects of their size in the products");
    Ok(())
}

/// `cargo xtask safe-statics [<file>...]`: the files named, or (none) the sources as `static` does.
pub fn run(root: &Path, files: &[String]) -> Result<(), String> {
    if files.is_empty() {
        return static_check(root);
    }
    let n = check_files(root, &files.iter().map(PathBuf::from).collect::<Vec<_>>())?;
    println!("safe-statics: {n} `safe static` declarations name objects of their size");
    Ok(())
}

/// This module's checks of `cargo xtask static` (build.rs collects them; `static_list` sorts them by name).
pub(crate) const STATIC_CHECKS: &[(&str, crate::StaticCheck)] = &[
    ("safe-statics", static_check),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// no spec clause (tooling): the declared sizes, among them an array sized by a named constant.
    #[test]
    fn sizes_come_from_the_table_and_unknown_types_fail() {
        assert_eq!(size_of("core::sync::atomic::AtomicUsize"), Ok(8));
        assert_eq!(size_of("AtomicBool"), Ok(1));
        assert_eq!(size_of("core::sync::atomic::AtomicI32"), Ok(4));
        assert_eq!(size_of("[core::sync::atomic::AtomicUsize; 2]"), Ok(16));
        assert_eq!(size_of("[u8; niji_rt::start::private::TAG_LEN]"), Ok(64));
        assert!(size_of("Mystery").is_err());
        assert!(size_of("[u8; UNKNOWN]").is_err());
    }

    /// no spec clause (tooling): declarations with and without `link_name` (including Rust 2024 `#[unsafe(link_name = "...")]`); comments are not declarations.
    #[test]
    fn declarations_are_read_with_their_link_names() {
        let src = concat!(
            "unsafe extern \"C\" {\n",
            "    /// doc\n",
            "    #[cfg(not(test))]\n",
            "    #[link_name = \"__tag\"]\n",
            "    pub(crate) safe static TAG: [u8; 4];\n",
            "    #[unsafe(link_name = \"__tag24\")]\n",
            "    pub(crate) safe static TAG24: [u8; 4];\n",
            "    #[ unsafe ( link_name = \"__spaced\" ) ] // trailing comment\n",
            "    pub(crate) safe static SPACED: u64;\n",
            "    // safe static not_one: u8;\n",
            "    pub safe static environ: AtomicUsize;\n",
            "    pub(crate) static marker: u8;\n",
            "}\n",
        );
        let d = decls_in("f.rs", src).expect("parses");
        assert_eq!(d, vec![
            Decl { at: "f.rs:5".into(), sym: "__tag".into(), ty: "[u8; 4]".into() },
            Decl { at: "f.rs:7".into(), sym: "__tag24".into(), ty: "[u8; 4]".into() },
            Decl { at: "f.rs:9".into(), sym: "__spaced".into(), ty: "u64".into() },
            Decl { at: "f.rs:11".into(), sym: "environ".into(), ty: "AtomicUsize".into() },
        ]);
        assert_eq!(link_name_attr("#[unsafe(link_name=\"compact\")]"), Some("compact"));
        assert_eq!(link_name_attr("#[unsafe(link_name = \"missing_paren\"]"), None);
        assert_eq!(link_name_attr("#[link_name = \"extra_paren\")]"), None);
        assert_eq!(link_name_attr("#[unsafe_other(link_name = \"nope\")]"), None);
        assert!(decls_in("f.rs", "    pub safe static x:\n        u8;\n").is_err(), "a split declaration is refused");
    }

    /// no spec clause (tooling): the tree walk opens only product cache key inputs (a read outside the key keeps
    /// `cargo xtask so` from storing its cache entry). Crate `a` is no product crate, so its `tests/`, `src/tests/`
    /// and `target/` files are outside the key; each holds invalid UTF-8, so reading one makes `decls` fail.
    #[test]
    fn declarations_outside_the_product_cache_key_are_not_read() {
        let root = std::env::temp_dir().join(format!("xtask-safe-statics-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let decl = "unsafe extern \"C\" {\n    pub safe static flag: u8;\n}\n";
        for rel in ["crates/a/src/lib.rs", "crates/a/tests/t.rs", "crates/a/src/tests/m.rs", "crates/a/target/g.rs"] {
            let p = root.join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            let mut text = decl.as_bytes().to_vec();
            if rel != "crates/a/src/lib.rs" {
                text.push(0xff);
            }
            fs::write(&p, text).unwrap();
        }
        let got = decls(&root);
        let _ = fs::remove_dir_all(&root);
        let at: Vec<String> = got.expect("a file outside the key was read").into_iter().map(|d| d.at).collect();
        assert_eq!(at, vec!["crates/a/src/lib.rs:2".to_string()]);
    }

    /// no spec clause (tooling): an object of the declared size passes; an absolute (`--defsym`) symbol, a label,
    /// a missing symbol and a size mismatch each fail with their reason.
    #[test]
    fn markers_and_size_mismatches_are_refused() {
        let elf = "File: libc.a(fold.o)\n\nSymbol table '.symtab' contains 6 entries:\n   Num:    Value          Size Type    Bind   Vis      Ndx Name\n     0: 0000000000000000     0 NOTYPE  LOCAL  DEFAULT  UND \n     1: 0000000000000000     8 OBJECT  GLOBAL DEFAULT    5 word\n     2: 0000000000000000     0 NOTYPE  GLOBAL HIDDEN     3 page0\n     3: 000000000000fff9     0 NOTYPE  GLOBAL DEFAULT  ABS own\n     4: 0000000000000010     1 OBJECT  GLOBAL DEFAULT    5 flag@@NIJI_PRIVATE\n     5: 0000000000000000     0 NOTYPE  GLOBAL DEFAULT  UND gone\n";
        let mut defs = BTreeMap::new();
        defs_in("libc.a", elf, &mut defs);
        let d = |sym: &str, ty: &str| Decl { at: "f.rs:1".into(), sym: sym.into(), ty: ty.into() };
        assert!(problems(&[d("word", "AtomicUsize"), d("flag", "AtomicBool")], &defs).is_empty());
        let p = problems(&[d("own", "u8")], &defs);
        assert!(p.len() == 1 && p[0].contains("absolute symbol") && p[0].contains("address marker"), "{p:?}");
        let p = problems(&[d("page0", "u8")], &defs);
        assert!(p.len() == 1 && p[0].contains("NOTYPE of size 0") && p[0].contains("address marker"), "{p:?}");
        let p = problems(&[d("gone", "u8")], &defs);
        assert!(p.len() == 1 && p[0].contains("no object defines"), "{p:?}");
        let p = problems(&[d("flag", "AtomicUsize")], &defs);
        assert!(p.len() == 1 && p[0].contains("declares 8 bytes") && p[0].contains("has 1"), "{p:?}");
    }
}
