//! The modes of the products in `target/niji`: set by content, never left to the umask of whoever built them.
//!
//! libniji ignores a trusted file (a library the search found, a locale or zone file, the loader's cache) that
//! its group or others can write (D-X.254), so a product tree made under umask 0002 (mode 0775 / 0664) is
//! refused by a set-ID program where one made under 0022 is used. [`settle`] gives every product the mode
//! of an installed file: 0755 for an ELF executable or shared object, a `#!` script and a directory, 0644 for
//! everything else. It runs at the end of every `cargo xtask so` (a build, a cache restore or an import), so
//! no writer of a product has to remember it.

use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;

/// The mode of an executable product (ELF executable or shared object, script) and of a directory.
pub(crate) const EXEC: u32 = 0o755;
/// The mode of every other product.
pub(crate) const DATA: u32 = 0o644;

/// The mode a regular file starting with `head` (its first bytes, up to 18) gets.
pub(crate) fn mode_for(head: &[u8]) -> u32 {
    // ELF identification, then e_type (little-endian, offset 16): ET_EXEC 2, ET_DYN 3.
    let elf_run = head.len() >= 18 && head.starts_with(b"\x7fELF") && matches!(head[16..18], [2 | 3, 0]);
    if elf_run || head.starts_with(b"#!") { EXEC } else { DATA }
}

/// Give every file and directory under `dir` (and `dir` itself) its product mode; symbolic links are left
/// alone (their mode is not used). The number of entries whose mode changed.
// FS-ORDER: every entry is visited; the order of visiting is irrelevant
pub(crate) fn settle(dir: &Path) -> Result<usize, String> {
    let err = |p: &Path, e: std::io::Error| format!("{}: {e}", p.display());
    let mut changed = 0;
    let mut todo = vec![dir.to_path_buf()];
    while let Some(p) = todo.pop() {
        let m = fs::symlink_metadata(&p).map_err(|e| err(&p, e))?;
        let want = if m.is_dir() {
            for e in fs::read_dir(&p).map_err(|e| err(&p, e))? {
                todo.push(e.map_err(|e| err(&p, e))?.path());
            }
            EXEC
        } else if m.is_file() {
            let mut head = [0u8; 18];
            let n = read_head(&p, &mut head).map_err(|e| err(&p, e))?;
            mode_for(&head[..n])
        } else {
            continue;
        };
        if m.permissions().mode() & 0o7777 != want {
            fs::set_permissions(&p, fs::Permissions::from_mode(want)).map_err(|e| err(&p, e))?;
            changed += 1;
        }
    }
    Ok(changed)
}

fn read_head(p: &Path, buf: &mut [u8]) -> std::io::Result<usize> {
    use std::io::Read as _;
    let mut f = fs::File::open(p)?;
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// The entries under `dir` that group or others can write (sorted): what a set-ID program would refuse.
pub(crate) fn writable(dir: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(p) = todo.pop() {
        let m = fs::symlink_metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        if m.is_dir() {
            for e in fs::read_dir(&p).map_err(|e| format!("{}: {e}", p.display()))? {
                todo.push(e.map_err(|e| format!("{}: {e}", p.display()))?.path());
            }
        }
        if !m.file_type().is_symlink() && m.permissions().mode() & 0o022 != 0 {
            out.push(format!("{} {:o}", p.strip_prefix(dir).unwrap_or(&p).display(), m.permissions().mode() & 0o7777));
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(p: &Path) -> u32 {
        fs::symlink_metadata(p).unwrap().permissions().mode() & 0o7777
    }

    /// no spec clause (D-X.254: a trusted file group or others can write is ignored). A tree as umask 0002
    /// leaves it (0775 / 0664) gets the installed modes by content: shared object, executable and script
    /// 0755, relocatable object, archive and data 0644, directories 0755; links untouched; a second pass
    /// changes nothing.
    #[test]
    fn settle_sets_modes_by_content_whatever_the_umask_left() {
        let d = std::env::temp_dir().join(format!("xtask-product-modes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("sub/deeper")).unwrap();
        let elf = |ty: u8| {
            let mut h = b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0".to_vec();
            h.extend([ty, 0, 0x3e, 0]);
            h
        };
        let files: [(&str, Vec<u8>, u32); 7] = [
            ("libc.so.6", elf(3), EXEC),
            ("sub/ldconfig", elf(2), EXEC),
            ("crt1.o", elf(1), DATA),
            ("ldd", b"#!/bin/sh\n".to_vec(), EXEC),
            ("libc.a", b"!<arch>\n".to_vec(), DATA),
            ("sub/deeper/LC_CTYPE", b"x".to_vec(), DATA),
            ("short", b"\x7fEL".to_vec(), DATA),
        ];
        for (name, bytes, _) in &files {
            fs::write(d.join(name), bytes).unwrap();
            fs::set_permissions(d.join(name), fs::Permissions::from_mode(0o664)).unwrap();
        }
        fs::set_permissions(d.join("sub/ldconfig"), fs::Permissions::from_mode(0o775)).unwrap();
        for s in ["", "sub", "sub/deeper"] {
            fs::set_permissions(d.join(s), fs::Permissions::from_mode(0o775)).unwrap();
        }
        std::os::unix::fs::symlink("libc.so.6", d.join("libc.so")).unwrap();
        assert!(writable(&d).unwrap().len() == 10, "the planted tree: {:?}", writable(&d));
        assert_eq!(settle(&d).unwrap(), 10);
        for (name, _, want) in &files {
            assert_eq!(mode(&d.join(name)), *want, "{name}");
        }
        for s in ["", "sub", "sub/deeper"] {
            assert_eq!(mode(&d.join(s)), EXEC, "directory {s:?}");
        }
        assert!(writable(&d).unwrap().is_empty());
        assert_eq!(settle(&d).unwrap(), 0, "a settled tree is left as it is");
        fs::remove_dir_all(&d).unwrap();
    }
}
