//! The locale archive and category files take the shared trust verdict (D-X.254, TRUSTED-FILES-DESIGN
//! F4-F6): a file that fails it is as the file absent (`map` gives `ENOENT`, so `setlocale` finds
//! the locale not installed); the real user's own file under `LOCPATH` is used. no spec clause.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects, missing_docs)]

use niji_boundary::locale::Glue;
use niji_kernel::errno::Errno;
use niji_legacy::global_locale::Mapper;
use std::os::unix::fs::{MetadataExt, PermissionsExt};

fn dir() -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("niji-locale-trust-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// Trace: no spec clause (libniji trust boundary for the locale archive and category files; TRUSTED-FILES-DESIGN F4-F6, D-X.253).
#[test]
fn locale_files_take_the_verdict() {
    let d = dir();
    let put = |name: &str, mode: u32, bytes: &[u8]| {
        let p = d.join(name);
        std::fs::write(&p, bytes).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(mode)).unwrap();
        p.as_os_str().as_encoded_bytes().to_vec()
    };
    let bytes = [7u8; 64];
    // The real user's 0644 file (a LOCPATH file) is used.
    let (_, len, _) = Glue.map(&put("LC_CTYPE", 0o644, &bytes)).unwrap();
    assert_eq!(len, 64);
    // Writable by group or others: as absent, for a category file and for an archive.
    assert_eq!(Glue.map(&put("LC_TIME", 0o666, &bytes)).err(), Some(Errno::ENOENT), "0666 category file");
    assert_eq!(Glue.map(&put("LC_TIME2", 0o664, &bytes)).err(), Some(Errno::ENOENT), "0664 category file");
    assert_eq!(Glue.map(&put("locale-archive", 0o666, &bytes)).err(), Some(Errno::ENOENT), "0666 archive");
    // A directory or a FIFO is no locale file.
    assert_eq!(Glue.map(d.as_os_str().as_encoded_bytes()).err(), Some(Errno::ENOENT), "directory");
    // An empty file is no locale file either.
    assert_eq!(Glue.map(&put("empty", 0o644, b"")).err(), Some(Errno::ENOENT), "empty");
    // A file of another owner needs root to make.
    if std::fs::metadata(&d).unwrap().uid() == 0 {
        let p = put("LC_NUMERIC", 0o644, &bytes);
        std::os::unix::fs::chown(std::str::from_utf8(&p).unwrap(), Some(12345), None).unwrap();
        assert_eq!(Glue.map(&p).err(), Some(Errno::ENOENT), "another user's file");
    } else {
        eprintln!("skip: the other-owner case needs root to chown a file");
    }
    let _ = std::fs::remove_dir_all(&d);
}
