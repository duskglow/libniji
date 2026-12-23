//! Template files and fragments, the C++ linkage check and the staged header tree.

use super::*;

/// The C++-only declarations of a template (HEADERS-STAGE2-GAPS-T): a line starting with `template` or `inline` (C++
/// in a libniji template; C code uses `static` or the `__extern_inline` forms) must be in an `extern "C++" { }`
/// block, and the template opens or closes no `extern "C"` block of its own (its C block is `__NIJI_BEGIN_C` ..
/// `__NIJI_END_C`). A program may include the header inside an `extern "C" { }` of its own (jemalloc's
/// src/jemalloc_cpp.cpp): ending the header's C block there leaves the program's open, and a C function has one
/// declaration per name, so overloads or a template fail; `extern "C++"` gives C++ linkage inside any block.
/// Preprocessor lines are not read; braces are counted per `#if` branch (an `#else` starts again from the depth at
/// its `#if`), so a `}` below the template's own depth is a C block the template did not open.
/// The first words of a template line that make it a C++ declaration ([`cxx_linkage_problems`]).
pub(super) const CXX_ONLY: [&str; 2] = ["template", "inline"];

pub(super) fn cxx_linkage_problems(h: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let (mut in_comment, mut directive) = (false, false);
    let (mut depth, mut cxx) = (0i64, None::<i64>);
    let mut branches: Vec<i64> = Vec::new();
    let braces = |c: &str| c.matches('{').count() as i64 - c.matches('}').count() as i64;
    for (n, line) in text.lines().enumerate() {
        let n = n + 1;
        let code = code_of(line, &mut in_comment);
        let c = code.trim();
        if directive || c.starts_with('#') {
            directive = line.trim_end().ends_with('\\');
            let d = c.trim_start_matches('#').trim_start();
            if d.starts_with("if") {
                branches.push(depth);
            } else if d.starts_with("el") {
                depth = *branches.last().unwrap_or(&depth);
            } else if d.starts_with("endif") {
                branches.pop();
            }
            continue;
        }
        let words: Vec<&str> = c.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_' || ch == '"' || ch == '+')).filter(|w| !w.is_empty()).collect();
        if words.first() == Some(&"extern") && words.get(1) == Some(&"\"C++\"") && c.contains('{') {
            cxx = Some(cxx.unwrap_or(0) + braces(c));
            continue;
        }
        if let Some(d) = cxx {
            let d = d + braces(c);
            cxx = (d > 0).then_some(d);
            continue;
        }
        if words.first() == Some(&"extern") && words.get(1) == Some(&"\"C\"") && c.contains('{') {
            out.push(format!("headers/{h}: line {n}: opens an extern \"C\" block of its own; declare C++-only declarations in extern \"C++\" {{ }} instead"));
            continue;
        }
        if words.first().is_some_and(|w| CXX_ONLY.contains(w)) {
            out.push(format!("headers/{h}: line {n}: a C++ declaration (`{}`) outside an extern \"C++\" {{ }} block: it has C linkage inside a program's extern \"C\" block", words[0]));
        }
        depth += braces(c);
        if depth < 0 {
            out.push(format!("headers/{h}: line {n}: closes a block the template did not open (its extern \"C\"); declare C++-only declarations in extern \"C++\" {{ }} instead"));
            depth = 0;
        }
    }
    out
}

/// Every file below `base` (paths relative to it, sorted; symbolic links followed); none when `base` does
/// not exist.
pub(super) fn files_below(base: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut stack = if base.is_dir() { vec![base.to_path_buf()] } else { Vec::new() };
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            if p.is_dir() {
                stack.push(p);
            } else if let Some(rel) = p.strip_prefix(base).ok().and_then(|r| r.to_str()) {
                out.push(rel.to_string());
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The marker line that takes a template's fragments (`headers/<path>.h.d/*.frag`).
pub(super) const FRAGMENTS: &str = "@@fragments";

/// The text of template `h` (path without `.in`) with its `@@fragments` line replaced by its fragments, in file-name
/// order. Each fragment ends in a newline. A `.d` directory without the marker, a second marker, a marker without
/// a directory, or a file in it that is not `.frag`, is an error: a fragment is never dropped silently.
pub(super) fn template_text(root: &Path, h: &str) -> Result<String, String> {
    let at = root.join(TEMPLATES).join(format!("{h}.in"));
    let text = fs::read_to_string(&at).map_err(|e| format!("{}: {e}", at.display()))?;
    let dir = root.join(TEMPLATES).join(format!("{h}.d"));
    let markers = text.lines().filter(|l| l.trim_end() == FRAGMENTS).count();
    if markers == 0 {
        return if dir.exists() { Err(format!("headers/{h}.d: headers/{h}.in has no {FRAGMENTS} line")) } else { Ok(text) };
    }
    if markers > 1 {
        return Err(format!("headers/{h}.in: {markers} {FRAGMENTS} lines (at most one)"));
    }
    if !dir.is_dir() {
        return Err(format!("headers/{h}.in: {FRAGMENTS} but no directory headers/{h}.d"));
    }
    let mut frags = Vec::new();
    for e in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
        let p = e.map_err(|e| e.to_string())?.path();
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
        if !p.is_file() || !name.ends_with(".frag") {
            return Err(format!("headers/{h}.d/{name}: not a .frag file"));
        }
        frags.push((name, p));
    }
    frags.sort();
    let mut body = String::new();
    for (name, p) in &frags {
        let t = fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        if !t.ends_with('\n') {
            return Err(format!("headers/{h}.d/{name}: does not end in a newline"));
        }
        if t.lines().any(|l| l.trim_end() == FRAGMENTS) {
            return Err(format!("headers/{h}.d/{name}: a fragment holds no {FRAGMENTS} line"));
        }
        body.push_str(&t);
    }
    let mut out = String::with_capacity(text.len() + body.len());
    for l in text.split_inclusive('\n') {
        if l.trim_end() == FRAGMENTS {
            out.push_str(&body);
        } else {
            out.push_str(l);
        }
    }
    Ok(out)
}

/// `headers/<path>.h.d` directories whose template does not exist (a fragment of no header).
pub(super) fn orphan_fragment_dirs(root: &Path, names: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut stack = vec![root.join(TEMPLATES)];
    while let Some(d) = stack.pop() {
        for e in fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let rel = p.strip_prefix(root.join(TEMPLATES)).ok().and_then(|r| r.to_str()).unwrap_or("").to_string();
            match rel.strip_suffix(".d") {
                Some(h) if h.ends_with(".h") => {
                    if !names.iter().any(|n| n == h) {
                        out.push(format!("headers/{rel}: no template headers/{h}.in"));
                    }
                }
                _ => stack.push(p),
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Every template under `headers/` (path relative to it, without `.in`).
pub(super) fn templates(root: &Path) -> Result<Vec<String>, String> {
    Ok(files_below(&root.join(TEMPLATES))?.into_iter().filter_map(|r| r.strip_suffix(".in").map(String::from)).collect())
}

/// The kernel UAPI directories `stage` copies from the build host (plan/headers.md 2.4, staging), with the
/// places a distribution puts each; the first that exists is used, a missing one is skipped.
pub(super) const UAPI: &[(&str, &[&str])] = &[
    ("linux", &["/usr/include/linux"]),
    ("asm", &["/usr/include/x86_64-linux-gnu/asm", "/usr/include/asm"]),
    ("asm-generic", &["/usr/include/asm-generic"]),
    ("drm", &["/usr/include/drm"]),
    ("misc", &["/usr/include/misc"]),
    ("mtd", &["/usr/include/mtd"]),
    ("rdma", &["/usr/include/rdma"]),
    ("sound", &["/usr/include/sound"]),
    ("video", &["/usr/include/video"]),
    ("xen", &["/usr/include/xen"]),
];

/// Swap `tmp` into `dst` via `backup`, restoring `backup` if the final rename fails so `dst` is never lost.
pub(super) fn swap_dir(tmp: &Path, dst: &Path, backup: &Path) -> Result<(), String> {
    let _ = fs::remove_dir_all(backup);
    let had_dst = dst.symlink_metadata().is_ok();
    if had_dst {
        fs::rename(dst, backup).map_err(|e| format!("stage: {}: {e}", dst.display()))?;
    }
    if let Err(e) = fs::rename(tmp, dst) {
        if had_dst {
            let _ = fs::rename(backup, dst);
        }
        return Err(format!("stage: {}: {e}", dst.display()));
    }
    if had_dst {
        let _ = fs::remove_dir_all(backup);
    }
    Ok(())
}

/// Copy each `(source file, path)` to `dst/path`, built in a fresh sibling directory and swapped into place,
/// so a reader never sees a half-written tree and a failed rename restores the previous tree. Two sources giving
/// one path is an error.
pub(super) fn stage_tree(dst: &Path, files: &[(std::path::PathBuf, String)]) -> Result<usize, String> {
    let parent = dst.parent().ok_or("stage: no parent")?;
    fs::create_dir_all(parent).map_err(|e| format!("stage: {}: {e}", parent.display()))?;
    let name = dst.file_name().and_then(|n| n.to_str()).unwrap_or("stage");
    let pid = std::process::id();
    let tmp = parent.join(format!(".{name}.{pid}"));
    let backup = parent.join(format!(".{name}.{pid}.bak"));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(|e| format!("stage: {}: {e}", tmp.display()))?;
    let mut seen = BTreeSet::new();
    for (src, rel) in files {
        if !seen.insert(rel.as_str()) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(format!("stage: {rel} comes from two trees (the second is {})", src.display()));
        }
        let to = tmp.join(rel);
        if let Err(e) = fs::create_dir_all(to.parent().ok_or("stage: no parent")?) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e.to_string());
        }
        if let Err(e) = fs::copy(src, &to) {
            let _ = fs::remove_dir_all(&tmp);
            return Err(format!("stage: {}: {e}", src.display()));
        }
    }
    if let Err(e) = swap_dir(&tmp, dst, &backup) {
        let _ = fs::remove_dir_all(&tmp);
        return Err(e);
    }
    Ok(files.len())
}

/// `cargo xtask so`'s header step: `out/include` = libniji's libc headers (`libc-include/`) plus the native C
/// ABI's (`include/`), and `out/uapi` = the build host's kernel UAPI headers (the `UAPI` list). A program built
/// against libniji's headers uses `-nostdinc -isystem out/include -isystem <compiler include> -isystem out/uapi`.
/// Stages the committed `libc-include/` as it is: whether it matches the templates and the generator is
/// `headers-gen-check`'s question (CI and `cargo xtask precheck`), not every product build's (TOOLING-PAPERCUTS: the
/// check cost each build the whole generator, and a plant on a template or the generator failed in it before the
/// plant's own command ran).
pub fn stage(root: &Path, out: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    for dir in [OUT, "include"] {
        let base = root.join(dir);
        files.extend(files_below(&base)?.into_iter().map(|r| (base.join(&r), r)));
    }
    let n = stage_tree(&out.join("include"), &files)?;
    let mut uapi = Vec::new();
    let mut used = Vec::new();
    for (name, places) in UAPI {
        if let Some(src) = places.iter().map(Path::new).find(|p| p.is_dir()) {
            uapi.extend(files_below(src)?.into_iter().map(|r| (src.join(&r), format!("{name}/{r}"))));
            used.push(*name);
        }
    }
    let u = stage_tree(&out.join("uapi"), &uapi)?;
    println!("so: headers staged: {n} in {}/include, {u} kernel UAPI headers ({}) in {}/uapi", out.display(), used.join(" "), out.display());
    Ok(())
}

/// (path under `libc-include/`, text) per header, and the problems found.
pub(super) type Generated = (Vec<(String, String)>, Vec<String>);

/// The `#include <x>` lines of a template whose `x` is `known` and that are not conditional: an include right after
/// `@@when` or an `#if` line is conditional, so its names stay emitted in this header under this header's own conditions.
pub(super) fn unconditional_includes(text: &str, known: impl Fn(&str) -> bool) -> Vec<String> {
    let mut prev = "";
    let mut out = Vec::new();
    for l in text.lines() {
        let inc = l.trim_start().strip_prefix('#').map(str::trim_start).and_then(|l| l.strip_prefix("include")).and_then(|l| l.trim().strip_prefix('<')).and_then(|l| l.strip_suffix('>'));
        if let Some(x) = inc.filter(|x| known(x) && !prev.starts_with("@@when") && !prev.trim_start().starts_with("#if")) {
            out.push(x.to_string());
        }
        prev = l;
    }
    out
}
