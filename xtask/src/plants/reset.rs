//! PLANTS-COPY-RESET-OUTPUTS: after each plant the copy is put back to the state it had just before the plant, every
//! file the plant's command wrote included, however the command ended (passed, failed, killed by the timeout), so the
//! next plant in the copy gets the verdict it would get alone (team finding #29: a plant's command regenerated
//! `libc-include/signal.h` from its mutant template; restoring the template left the generated header planted, and
//! the next plant, which does not regenerate, failed on it).
//!
//! The copy has two areas, judged differently:
//! - the source area (everything outside `target/` and `fuzz/target/`, and outside `.git`, git's own bookkeeping):
//!   restored by content. A path the plant added is removed; a file or symlink it changed or removed is written again
//!   with the text it had before the plant, with a fresh mtime, newer than anything a build in the plant made from
//!   the planted text (as the plant's own file is restored). That text comes from [`Snapshot::stash`] for files
//!   written since the copy was made (a baseline command's outputs, earlier restores) and from the tree otherwise
//!   (the copy equalled it then); a tree file changed since the run started (its state is not the one
//!   [`tree`] recorded before the copy was made) is refused rather than copied.
//! - the target area (`target/`, `fuzz/target/`), outside cargo's own cache entries ([`super::CARGO_PROFILE_ENTRIES`]
//!   of each profile directory; cargo's fingerprints judge those against the restored sources' fresh mtimes): before
//!   the plant every file and symlink gets a hard link in [`BACKUP`]; after it, one the plant replaced (a new inode)
//!   or removed is put back from its link (the very bytes, times and inode it had), one the plant added is removed,
//!   and one it rewrote in place (same inode, so the link holds the new bytes too) cannot be put back: it is removed
//!   ([`Reset::lost`]), as a cold copy lacks it, and its producer makes it again. The caller rebuilds the products
//!   before the next plant that reads them when anything was lost, since a lost file may be a product.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::Path;

/// The hard links of the target area's files taken before a plant, inside the copy's `target/` (the same file
/// system, which hard links need, and invisible to the tree scans plant commands run). Removed after each plant, and
/// by every warm sync before it prunes `target/` ([`super::sync_warm`]).
pub const BACKUP: &str = "target/.plants-pre-plant";

/// The build-output areas of a copy (the directories [`super::COPY_EXCLUDES`] leaves out of a copy).
const TARGET_AREAS: [&str; 2] = ["target", "fuzz/target"];

/// What a path is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    File,
    Link,
    Dir,
    /// A fifo, socket or device node.
    Other,
}

/// What a path's state is compared by: a directory by kind and mode; anything else also by inode, size, mtime and
/// ctime (ctime changes with every write, rename, link and mode change, and no program can set it back).
#[derive(Clone, PartialEq, Eq, Debug)]
struct Stat {
    kind: Kind,
    mode: u32,
    ino: u64,
    size: u64,
    mtime: (i64, i64),
    ctime: (i64, i64),
}

impl Stat {
    fn of(m: &fs::Metadata) -> Stat {
        let t = m.file_type();
        let kind = if t.is_symlink() { Kind::Link } else if t.is_dir() { Kind::Dir } else if t.is_file() { Kind::File } else { Kind::Other };
        Stat { kind, mode: m.mode() & 0o7777, ino: m.ino(), size: m.size(), mtime: (m.mtime(), m.mtime_nsec()), ctime: (m.ctime(), m.ctime_nsec()) }
    }

    fn same(&self, now: &Stat) -> bool {
        if self.kind == Kind::Dir { self.kind == now.kind && self.mode == now.mode } else { self == now }
    }
}

/// A moment in the file systems' own clock: the ctime of a file made then (the kernel stamps files from a coarse clock
/// that can run a tick behind the system time, so a file's times are compared with another file's only).
pub type Mark = (i64, i64);

/// Make a file `path` (removed again) and return its ctime.
pub fn mark(path: &Path) -> Result<Mark, String> {
    fs::write(path, "").map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    let m = fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let _ = fs::remove_file(path);
    Ok((m.ctime(), m.ctime_nsec()))
}

/// What the copy was made from and when: `tree`, the state of every source-area path of the tree just before the copy
/// was made or synced ([`tree`]; a tree file whose state differs later changed during the run, and is not the copy's
/// text), and `ready`, a mark taken after (a copy file with a later or equal ctime was written in the copy since: its
/// text is stashed; the mark's coarse tick can only make that stash more files than needed).
pub struct Marks {
    pub tree: Tree,
    pub ready: Mark,
}

/// The state of every source-area path of a tree, by path relative to it.
pub struct Tree(BTreeMap<String, Stat>);

/// Record the tree `src`'s source area (everything outside `.git` and the target directories) before it is copied.
pub fn tree(src: &Path) -> Result<Tree, String> {
    fn walk_tree(src: &Path, rel: &str, out: &mut BTreeMap<String, Stat>) -> Result<(), String> {
        let dir = src.join(rel);
        for e in fs::read_dir(&dir).map_err(|e| format!("{}: {e}", dir.display()))? {
            let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
            let path = join(rel, &e.file_name().to_string_lossy());
            if path == ".git" || in_target(&path) {
                continue;
            }
            let meta = fs::symlink_metadata(src.join(&path)).map_err(|e| format!("{path}: {e}"))?;
            let stat = Stat::of(&meta);
            let is_dir = stat.kind == Kind::Dir;
            out.insert(path.clone(), stat);
            if is_dir {
                walk_tree(src, &path, out)?;
            }
        }
        Ok(())
    }
    let mut out = BTreeMap::new();
    walk_tree(src, "", &mut out)?;
    Ok(Tree(out))
}

/// The copy just before a plant.
pub struct Snapshot {
    /// Every path of both areas (relative to the copy) and its state.
    stats: BTreeMap<String, Stat>,
    /// The bytes (a symlink: its target) of every source-area file written in the copy since `ready`.
    stash: BTreeMap<String, Vec<u8>>,
    /// The target-area paths with a hard link in [`BACKUP`].
    linked: BTreeSet<String>,
    /// Target-area directories that could not be read (a test's deliberately unreadable directory): kept as they are,
    /// what is below them is not judged.
    opaque: BTreeSet<String>,
}

impl Snapshot {
    /// How many paths it records, how many of them have a hard link, and how many directories it could not read.
    pub fn counts(&self) -> (usize, usize, usize) {
        (self.stats.len(), self.linked.len(), self.opaque.len())
    }
}

/// What a reset did.
#[derive(Debug, Default)]
pub struct Reset {
    /// Source-area paths written again (or made again, a directory) with their pre-plant text and mode.
    pub restored: usize,
    /// Target-area paths put back from their hard link.
    pub relinked: usize,
    /// Paths the plant added, removed (a directory with everything in it counts once).
    pub removed: usize,
    /// Target-area paths the plant rewrote in place (or a non-file it changed): removed, not restored.
    pub lost: Vec<String>,
}

fn in_target(rel: &str) -> bool {
    TARGET_AREAS.iter().any(|t| rel == *t || rel.strip_prefix(t).is_some_and(|r| r.starts_with('/')))
}

fn join(rel: &str, name: &str) -> String {
    if rel.is_empty() { name.to_string() } else { format!("{rel}/{name}") }
}

/// Walk the copy: every path of both areas into `stats`, not following symlinks, skipping `.git`, [`BACKUP`] and
/// cargo's cache entries of each profile directory. With `record` (the `ready` mark: a snapshot), each target-area
/// file and symlink first gets its hard link in [`BACKUP`] (into `linked`; its stat is taken after the link, which
/// changes its ctime), and each source-area file written since `ready` is stashed. A target-area directory that
/// cannot be read goes into `opaque`; one already in `skip` is not descended into.
fn walk(copy: &Path, rel: &str, record: Option<Mark>, skip: &BTreeSet<String>, out: &mut Snapshot) -> Result<(), String> {
    let dir = copy.join(rel);
    let entries = match fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(_) if in_target(rel) => {
            out.opaque.insert(rel.to_string());
            return Ok(());
        }
        Err(e) => return Err(format!("{}: {e}", dir.display())),
    };
    let profile = in_target(rel) && dir.join(".fingerprint").is_dir();
    for e in entries {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        let name = e.file_name().to_string_lossy().into_owned();
        let path = join(rel, &name);
        if path == ".git" || path == BACKUP || (profile && super::CARGO_PROFILE_ENTRIES.contains(&name.as_str())) {
            continue;
        }
        let target = in_target(&path);
        let full = copy.join(&path);
        let mut meta = fs::symlink_metadata(&full).map_err(|e| format!("{}: {e}", full.display()))?;
        if record.is_some() && target && (meta.is_file() || meta.file_type().is_symlink()) {
            let to = copy.join(BACKUP).join(&path);
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
            }
            // A file that cannot be linked (another file system) has no link: changed, it is lost, not restored.
            if fs::hard_link(&full, &to).is_ok() {
                out.linked.insert(path.clone());
                meta = fs::symlink_metadata(&full).map_err(|e| format!("{}: {e}", full.display()))?;
            }
        }
        let stat = Stat::of(&meta);
        if !target && record.is_some_and(|ready| (meta.ctime(), meta.ctime_nsec()) >= ready) {
            let bytes = match stat.kind {
                Kind::File => fs::read(&full).map_err(|e| format!("{}: {e}", full.display()))?,
                Kind::Link => fs::read_link(&full).map_err(|e| format!("{}: {e}", full.display()))?.into_os_string().into_encoded_bytes(),
                _ => Vec::new(),
            };
            out.stash.insert(path.clone(), bytes);
        }
        let is_dir = stat.kind == Kind::Dir;
        out.stats.insert(path.clone(), stat);
        if is_dir && !skip.contains(&path) {
            walk(copy, &path, record, skip, out)?;
        }
    }
    Ok(())
}

impl Snapshot {
    fn empty() -> Snapshot {
        Snapshot { stats: BTreeMap::new(), stash: BTreeMap::new(), linked: BTreeSet::new(), opaque: BTreeSet::new() }
    }
}

/// Whether `rel` is below one of `dirs`.
fn below(rel: &str, dirs: &BTreeSet<String>) -> bool {
    rel.match_indices('/').any(|(i, _)| dirs.contains(&rel[..i]))
}

/// Record the copy before a plant ([`Snapshot`]): its paths' states, the hard links of its target-area files, the
/// text of the source-area files written since `marks.ready`. A [`BACKUP`] a killed run left is removed first.
pub fn snapshot(copy: &Path, marks: &Marks) -> Result<Snapshot, String> {
    let backup = copy.join(BACKUP);
    if fs::symlink_metadata(&backup).is_ok() {
        super::remove_all(&backup)?;
    }
    let mut snap = Snapshot::empty();
    walk(copy, "", Some(marks.ready), &BTreeSet::new(), &mut snap)?;
    Ok(snap)
}

/// The text a source-area path `rel` had before the plant: stashed, else the tree's (refused when the tree's path
/// changed after the run started: its state is not the one recorded in `tree`).
fn source_text(src: &Path, rel: &str, kind: Kind, snap: &Snapshot, tree: &Tree) -> Result<Vec<u8>, String> {
    if let Some(b) = snap.stash.get(rel) {
        return Ok(b.clone());
    }
    let path = src.join(rel);
    let m = fs::symlink_metadata(&path).map_err(|e| format!("{rel}: not in the tree any more ({e}); the copy cannot be reset"))?;
    if Stat::of(&m).kind != kind || tree.0.get(rel) != Some(&Stat::of(&m)) {
        return Err(format!("{rel}: the tree's file changed after the run started; the copy cannot be reset to it"));
    }
    match kind {
        Kind::Link => Ok(fs::read_link(&path).map_err(|e| format!("{}: {e}", path.display()))?.into_os_string().into_encoded_bytes()),
        _ => fs::read(&path).map_err(|e| format!("{}: {e}", path.display())),
    }
}

/// Make `full` a directory with `mode`, removing what is there if it is not one.
fn ensure_dir(full: &Path, now: Option<&Stat>, mode: u32) -> Result<(), String> {
    if now.is_some_and(|n| n.kind != Kind::Dir) {
        super::remove_all(full)?;
    }
    if now.is_none_or(|n| n.kind != Kind::Dir) {
        fs::create_dir(full).map_err(|e| format!("{}: {e}", full.display()))?;
    }
    fs::set_permissions(full, fs::Permissions::from_mode(mode)).map_err(|e| format!("{}: {e}", full.display()))
}

/// Put the copy back to `snap` after a plant ([`Reset`]); `src` is the tree the copy was made from. [`BACKUP`] is
/// removed at the end.
pub fn reset(copy: &Path, src: &Path, snap: &Snapshot, marks: &Marks) -> Result<Reset, String> {
    use std::os::unix::ffi::OsStrExt as _;
    let mut now = Snapshot::empty();
    // A directory the plant made unreadable is opened up first (its mode is set back below).
    let mut tries = 0;
    loop {
        now.stats.clear();
        now.opaque.clear();
        walk(copy, "", None, &snap.opaque, &mut now)?;
        let shut: Vec<String> = now.opaque.iter().filter(|d| !snap.opaque.contains(*d)).cloned().collect();
        if shut.is_empty() || tries == 1 {
            break;
        }
        for d in shut {
            let _ = fs::set_permissions(copy.join(d), fs::Permissions::from_mode(0o700));
        }
        tries += 1;
    }
    let mut r = Reset::default();
    // What the plant added: removed, a directory once with everything below it.
    let mut gone = BTreeSet::new();
    for rel in now.stats.keys() {
        if snap.stats.contains_key(rel) || below(rel, &gone) {
            continue;
        }
        super::remove_all(&copy.join(rel))?;
        r.removed += 1;
        gone.insert(rel.clone());
    }
    // What it changed or removed, parents before children (a path sorts after every path it extends).
    for (rel, pre) in &snap.stats {
        let cur = now.stats.get(rel);
        if cur.is_some_and(|c| pre.same(c)) {
            continue;
        }
        let full = copy.join(rel);
        if pre.kind == Kind::Dir {
            ensure_dir(&full, cur, pre.mode)?;
            if in_target(rel) { r.relinked += 1 } else { r.restored += 1 }
            continue;
        }
        if in_target(rel) {
            let replaced = cur.is_none_or(|c| c.ino != pre.ino);
            if replaced && snap.linked.contains(rel) {
                if cur.is_some() {
                    super::remove_all(&full)?;
                }
                let from = copy.join(BACKUP).join(rel);
                match fs::rename(&from, &full) {
                    Ok(()) => r.relinked += 1,
                    // The plant removed the link too (`rm -rf target`): lost, as a file without a link.
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => r.lost.push(rel.clone()),
                    Err(e) => return Err(format!("{} -> {}: {e}", from.display(), full.display())),
                }
            } else {
                if cur.is_some() {
                    super::remove_all(&full)?;
                }
                r.lost.push(rel.clone());
            }
            continue;
        }
        let want = match pre.kind {
            Kind::File | Kind::Link => source_text(src, rel, pre.kind, snap, &marks.tree)?,
            _ => {
                // A fifo or socket in the source area cannot be made again from text.
                if cur.is_some() {
                    super::remove_all(&full)?;
                }
                r.lost.push(rel.clone());
                continue;
            }
        };
        let same_text = match (pre.kind, cur.map(|c| c.kind)) {
            (Kind::File, Some(Kind::File)) => fs::read(&full).is_ok_and(|b| b == want),
            (Kind::Link, Some(Kind::Link)) => fs::read_link(&full).is_ok_and(|t| t.as_os_str().as_bytes() == want.as_slice()),
            _ => false,
        };
        if !same_text {
            if cur.is_some_and(|c| c.kind != Kind::File || pre.kind != Kind::File) {
                super::remove_all(&full)?;
            }
            if pre.kind == Kind::Link {
                std::os::unix::fs::symlink(std::ffi::OsStr::from_bytes(&want), &full).map_err(|e| format!("{}: {e}", full.display()))?;
            } else {
                fs::write(&full, &want).map_err(|e| format!("cannot write {}: {e}", full.display()))?;
            }
        }
        if pre.kind == Kind::File && (!same_text || cur.is_some_and(|c| c.mode != pre.mode)) {
            fs::set_permissions(&full, fs::Permissions::from_mode(pre.mode)).map_err(|e| format!("{}: {e}", full.display()))?;
        }
        if !same_text || cur.is_some_and(|c| c.mode != pre.mode) {
            r.restored += 1;
        }
    }
    let backup = copy.join(BACKUP);
    if fs::symlink_metadata(&backup).is_ok() {
        super::remove_all(&backup)?;
    }
    Ok(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;

    fn w(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    fn read(root: &Path, rel: &str) -> String {
        fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    fn mode(root: &Path, rel: &str) -> u32 {
        fs::symlink_metadata(root.join(rel)).unwrap().mode() & 0o7777
    }

    fn chmod(root: &Path, rel: &str, mode: u32) {
        fs::set_permissions(root.join(rel), fs::Permissions::from_mode(mode)).unwrap();
    }

    fn ctime(p: &Path) -> Mark {
        let m = fs::symlink_metadata(p).unwrap();
        (m.ctime(), m.ctime_nsec())
    }

    /// A mark later than every time of `after` (the file system's clock is coarse: a mark taken at once may share
    /// their tick).
    fn mark_after(dir: &Path, after: &[PathBuf]) -> Mark {
        let last = after.iter().map(|p| ctime(p)).max().unwrap();
        loop {
            let m = mark(&dir.join(".mark")).unwrap();
            if m > last {
                return m;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    // no spec clause (PLANTS-COPY-RESET-OUTPUTS): every kind of change a plant's build or command makes in a copy is
    // undone: in the source area a file rewritten, removed, added or made executable, a directory removed or added,
    // a symlink pointed elsewhere, a file a baseline wrote (not in the tree) changed; in target/ a file replaced, removed
    // or added, a directory made unreadable; a target/ file rewritten in place is removed and reported lost; cargo's
    // cache entries are left to cargo. A tree file changed during the run is refused, not copied.
    #[test]
    fn a_reset_undoes_every_kind_of_change() {
        let base = std::env::temp_dir().join(format!("xtask-plants-reset-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (src, copy) = (base.join("tree"), base.join("copy"));
        for root in [&src, &copy] {
            w(root, "a.txt", "a\n");
            w(root, "c.sh", "c\n");
            w(root, "u.txt", "u\n");
            w(root, "d/b.txt", "b\n");
            w(root, "d2/f.txt", "f\n");
            symlink("a.txt", root.join("l")).unwrap();
        }
        chmod(&src, "c.sh", 0o644);
        chmod(&copy, "c.sh", 0o644);
        let tree = tree(&src).unwrap();
        w(&copy, "target/keep", "keep\n");
        w(&copy, "target/inplace", "inplace\n");
        w(&copy, "target/gone", "gone\n");
        w(&copy, "target/shut/inner", "inner\n");
        w(&copy, "target/debug/.fingerprint/x", "fp\n");
        w(&copy, "target/debug/deps/x", "dep\n");
        w(&copy, "target/debug/uplifted", "up\n");
        let ready = mark_after(&base, &[copy.join("target/debug/uplifted")]);
        // A baseline command's output, written after the copy was made: only the stash has its text.
        w(&copy, "gen.txt", "baseline\n");
        let marks = Marks { tree, ready };
        let snap = snapshot(&copy, &marks).unwrap();
        assert_eq!(snap.counts().1, 5, "a hard link of every target/ file outside cargo's cache entries");

        // The plant.
        w(&copy, "a.txt", "PLANTED\n");
        fs::remove_file(copy.join("d/b.txt")).unwrap();
        fs::remove_dir_all(copy.join("d2")).unwrap();
        w(&copy, "n.txt", "new\n");
        w(&copy, "nd/x/y", "new\n");
        chmod(&copy, "c.sh", 0o755);
        fs::remove_file(copy.join("l")).unwrap();
        symlink("n.txt", copy.join("l")).unwrap();
        w(&copy, "gen.txt", "PLANTED\n");
        w(&copy, "target/keep.new", "PLANTED\n");
        fs::rename(copy.join("target/keep.new"), copy.join("target/keep")).unwrap();
        w(&copy, "target/inplace", "PLANTED\n");
        fs::remove_file(copy.join("target/gone")).unwrap();
        w(&copy, "target/added/x", "PLANTED\n");
        w(&copy, "target/debug/deps/x", "rebuilt\n");
        chmod(&copy, "target/shut", 0o000);

        let r = reset(&copy, &src, &snap, &marks).unwrap();
        assert_eq!(r.lost, vec!["target/inplace".to_string()]);
        for (rel, text) in [("a.txt", "a\n"), ("d/b.txt", "b\n"), ("d2/f.txt", "f\n"), ("gen.txt", "baseline\n"), ("target/keep", "keep\n"), ("target/gone", "gone\n"), ("target/shut/inner", "inner\n"), ("target/debug/uplifted", "up\n")] {
            assert_eq!(read(&copy, rel), text, "{rel}");
        }
        assert_eq!(fs::read_link(copy.join("l")).unwrap(), Path::new("a.txt"));
        assert_eq!(mode(&copy, "c.sh"), 0o644);
        assert_eq!(mode(&copy, "target/shut"), snap.stats["target/shut"].mode);
        for gone in ["n.txt", "nd", "target/added", "target/inplace", BACKUP] {
            assert!(fs::symlink_metadata(copy.join(gone)).is_err(), "{gone} is still there");
        }
        assert_eq!(read(&copy, "target/debug/deps/x"), "rebuilt\n", "cargo's cache is cargo's to judge");
        assert_eq!((r.removed, r.relinked), (3, 3), "{r:?}");
        // Nothing left to undo: a second snapshot and reset change nothing.
        let again = snapshot(&copy, &marks).unwrap();
        let r = reset(&copy, &src, &again, &marks).unwrap();
        assert_eq!((r.restored, r.relinked, r.removed, r.lost.len()), (0, 0, 0, 0), "{r:?}");

        // A tree file changed after the run started is not what the copy was made from: refused.
        let snap = snapshot(&copy, &marks).unwrap();
        w(&copy, "u.txt", "PLANTED\n");
        w(&src, "u.txt", "changed in the tree\n");
        let e = reset(&copy, &src, &snap, &marks).unwrap_err();
        assert!(e.contains("u.txt") && e.contains("changed after the run started"), "{e}");
        let _ = fs::remove_dir_all(&base);
    }
}
