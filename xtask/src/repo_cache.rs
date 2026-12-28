//! Scoped, thread-safe read-only cache shared across the checks of `cargo xtask static`.
//!
//! Activating a cache with [`with_static_cache`] lets concurrent static checks share directory
//! listings, file contents, parsed records, and derived per-file analyses (comment-stripped text,
//! lexed tokens) without re-walking or re-reading the tree. Outside an active scope, or for any
//! path outside the active root (such as a unit test's temporary directory), every helper falls
//! back directly to `std::fs` so mutated test fixtures never observe stale data.
//!
//! This module depends only on `std`, keeping it usable from both product-path and tool modules.

use std::any::{Any, TypeId};
use std::borrow::Cow;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

const SHARDS: usize = 32;

/// Cached bytes of one file. Valid UTF-8 files are stored once as `Arc<str>` so both text and
/// byte readers share the same allocation without re-validating UTF-8.
#[derive(Clone)]
pub(crate) enum CachedBytes {
    Utf8(Arc<str>),
    Raw(Arc<[u8]>),
}

impl CachedBytes {
    pub(crate) fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Utf8(s) => s.as_bytes(),
            Self::Raw(b) => b,
        }
    }

    pub(crate) fn as_str_lossy(&self) -> Cow<'_, str> {
        match self {
            Self::Utf8(s) => Cow::Borrowed(s),
            Self::Raw(b) => String::from_utf8_lossy(b),
        }
    }
}

type DirEntries = Option<Arc<Vec<(PathBuf, bool)>>>;
type ExtraCell = Arc<OnceLock<Arc<dyn Any + Send + Sync>>>;
type DerivedMap = HashMap<(&'static str, PathBuf), Arc<dyn Any + Send + Sync>>;

struct StaticCache {
    root: PathBuf,
    canon: Option<PathBuf>,
    dirs: [RwLock<HashMap<PathBuf, DirEntries>>; SHARDS],
    files: [RwLock<HashMap<PathBuf, Result<CachedBytes, String>>>; SHARDS],
    derived: [RwLock<DerivedMap>; SHARDS],
    extras: Mutex<HashMap<(&'static str, TypeId), ExtraCell>>,
}

impl StaticCache {
    fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            canon: fs::canonicalize(root).ok(),
            dirs: std::array::from_fn(|_| RwLock::new(HashMap::new())),
            files: std::array::from_fn(|_| RwLock::new(HashMap::new())),
            derived: std::array::from_fn(|_| RwLock::new(HashMap::new())),
            extras: Mutex::new(HashMap::new()),
        }
    }

    fn matches_root(&self, root: &Path) -> bool {
        if root == self.root {
            return true;
        }
        if let Some(c) = &self.canon {
            if root == c {
                return true;
            }
            if let Ok(oc) = fs::canonicalize(root) {
                return oc == *c;
            }
        }
        false
    }

    fn owns_path(&self, path: &Path) -> bool {
        if path.starts_with(&self.root) {
            return true;
        }
        self.canon.as_ref().is_some_and(|c| path.starts_with(c))
    }
}

static ACTIVE: RwLock<Vec<(u64, Arc<StaticCache>)>> = RwLock::new(Vec::new());
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

struct CacheGuard {
    id: u64,
}

impl Drop for CacheGuard {
    fn drop(&mut self) {
        let mut guard = ACTIVE.write().unwrap_or_else(|p| p.into_inner());
        guard.retain(|(id, _)| *id != self.id);
    }
}

/// Runs `f` with a read-only cache active for `root`. The cache is removed on return or unwind.
pub(crate) fn with_static_cache<R>(root: &Path, f: impl FnOnce() -> R) -> R {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let cache = Arc::new(StaticCache::new(root));
    ACTIVE.write().unwrap_or_else(|p| p.into_inner()).push((id, cache));
    let _guard = CacheGuard { id };
    f()
}

fn shard_index(path: &Path) -> usize {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in path.as_os_str().as_encoded_bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    (h as usize) & (SHARDS - 1)
}

fn cache_for_root(root: &Path) -> Option<Arc<StaticCache>> {
    let guard = ACTIVE.read().unwrap_or_else(|p| p.into_inner());
    guard.iter().rev().find(|(_, c)| c.matches_root(root)).map(|(_, c)| Arc::clone(c))
}

fn cache_for_path(path: &Path) -> Option<Arc<StaticCache>> {
    let guard = ACTIVE.read().unwrap_or_else(|p| p.into_inner());
    guard.iter().rev().find(|(_, c)| c.owns_path(path)).map(|(_, c)| Arc::clone(c))
}

/// Lists immediate entries of `dir` as `(path, is_dir)`, sorted by path. Uses `DirEntry::file_type`
/// to avoid per-entry `stat` calls except on symlinks.
fn list_dir(dir: &Path) -> Option<Vec<(PathBuf, bool)>> {
    let rd = fs::read_dir(dir).ok()?;
    let mut out = Vec::new();
    for entry in rd.flatten() {
        let path = entry.path();
        let is_dir = match entry.file_type() {
            Ok(ft) if ft.is_dir() => true,
            Ok(ft) if ft.is_symlink() => path.is_dir(),
            Ok(_) => false,
            Err(_) => path.is_dir(),
        };
        out.push((path, is_dir));
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    Some(out)
}

/// Immediate sorted entries `(path, is_dir)` of `dir`, served from the active cache when owned.
pub(crate) fn read_dir_entries(dir: &Path) -> Option<Arc<Vec<(PathBuf, bool)>>> {
    let Some(cache) = cache_for_path(dir) else {
        return list_dir(dir).map(Arc::new);
    };
    let shard = &cache.dirs[shard_index(dir)];
    if let Some(hit) = shard.read().unwrap_or_else(|p| p.into_inner()).get(dir) {
        return hit.clone();
    }
    let loaded = list_dir(dir).map(Arc::new);
    let mut map = shard.write().unwrap_or_else(|p| p.into_inner());
    map.entry(dir.to_path_buf()).or_insert(loaded).clone()
}

/// Recursively collects every file under `dir` whose extension is in `exts`, in sorted path order.
pub(crate) fn walk_ext(dir: &Path, exts: &[&str], out: &mut Vec<PathBuf>) {
    let Some(entries) = read_dir_entries(dir) else { return };
    for (p, is_dir) in entries.iter() {
        if *is_dir {
            walk_ext(p, exts, out);
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e)) {
            out.push(p.clone());
        }
    }
}

/// Like [`walk_ext`], skipping any subdirectory whose file name equals `skip_dir`.
pub(crate) fn walk_ext_skip(dir: &Path, exts: &[&str], skip_dir: &str, out: &mut Vec<PathBuf>) {
    let Some(entries) = read_dir_entries(dir) else { return };
    for (p, is_dir) in entries.iter() {
        if *is_dir {
            if p.file_name().is_some_and(|n| n != skip_dir) {
                walk_ext_skip(p, exts, skip_dir, out);
            }
        } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| exts.contains(&e)) {
            out.push(p.clone());
        }
    }
}

/// Recursively collects every non-directory file under `dir`, in sorted path order.
pub(crate) fn walk_all(dir: &Path, out: &mut Vec<PathBuf>) {
    let Some(entries) = read_dir_entries(dir) else { return };
    for (p, is_dir) in entries.iter() {
        if *is_dir {
            walk_all(p, out);
        } else {
            out.push(p.clone());
        }
    }
}

fn load_cached_bytes(path: &Path) -> Result<CachedBytes, String> {
    let bytes = fs::read(path).map_err(|e| e.to_string())?;
    match String::from_utf8(bytes) {
        Ok(s) => Ok(CachedBytes::Utf8(Arc::from(s))),
        Err(e) => Ok(CachedBytes::Raw(Arc::from(e.into_bytes()))),
    }
}

fn get_or_load_file(cache: &StaticCache, path: &Path) -> Result<CachedBytes, String> {
    let shard = &cache.files[shard_index(path)];
    if let Some(hit) = shard.read().unwrap_or_else(|p| p.into_inner()).get(path) {
        return hit.clone();
    }
    let loaded = load_cached_bytes(path);
    let mut map = shard.write().unwrap_or_else(|p| p.into_inner());
    map.entry(path.to_path_buf()).or_insert(loaded).clone()
}

/// Reads `path` as raw bytes (or UTF-8 when valid), served from the active cache when owned.
pub(crate) fn read_bytes(path: &Path) -> Result<CachedBytes, String> {
    if let Some(cache) = cache_for_path(path) {
        return get_or_load_file(&cache, path);
    }
    fs::read(path).map(|b| CachedBytes::Raw(Arc::from(b))).map_err(|e| e.to_string())
}

/// Reads `path` as UTF-8 text, served from the active cache when owned.
pub(crate) fn read_to_string(path: &Path) -> Result<Arc<str>, String> {
    if let Some(cache) = cache_for_path(path) {
        return match get_or_load_file(&cache, path)? {
            CachedBytes::Utf8(s) => Ok(s),
            CachedBytes::Raw(_) => Err("stream did not contain valid UTF-8".into()),
        };
    }
    fs::read_to_string(path).map(Arc::from).map_err(|e| e.to_string())
}

/// Returns a per-root value computed at most once per active static-cache scope. Concurrent callers
/// for the same `(root, key)` wait on one `OnceLock` instead of duplicating the computation.
pub(crate) fn get_or_init_extra<T: Send + Sync + 'static>(
    root: &Path,
    key: &'static str,
    init: impl FnOnce() -> T,
) -> Arc<T> {
    let Some(cache) = cache_for_root(root) else {
        return Arc::new(init());
    };
    let cell = {
        let mut map = cache.extras.lock().unwrap_or_else(|p| p.into_inner());
        Arc::clone(map.entry((key, TypeId::of::<T>())).or_insert_with(|| Arc::new(OnceLock::new())))
    };
    let any = cell.get_or_init(|| Arc::new(init()));
    Arc::clone(any).downcast::<T>().expect("repo_cache extra type matches TypeId key")
}

/// Returns a per-file derived value (such as stripped text or lexed tokens) cached for the active
/// static-cache scope. Falls back to computing directly when no cache owns `path`.
pub(crate) fn get_or_init_derived<T: Send + Sync + 'static>(
    path: &Path,
    tag: &'static str,
    init: impl FnOnce() -> T,
) -> Arc<T> {
    let Some(cache) = cache_for_path(path) else {
        return Arc::new(init());
    };
    let shard = &cache.derived[shard_index(path)];
    let key = (tag, path.to_path_buf());
    if let Some(hit) = shard.read().unwrap_or_else(|p| p.into_inner()).get(&key)
        && let Ok(typed) = Arc::clone(hit).downcast::<T>()
    {
        return typed;
    }
    let val = Arc::new(init());
    let mut map = shard.write().unwrap_or_else(|p| p.into_inner());
    let entry = map.entry(key).or_insert_with(|| Arc::clone(&val) as Arc<dyn Any + Send + Sync>);
    Arc::clone(entry).downcast::<T>().unwrap_or(val)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn tmp_dir(tag: &str) -> PathBuf {
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("xtask-repo-cache-{}-{tag}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    // no spec clause (tooling): cache serves matching root, isolates other roots, and clears on drop/panic.
    #[test]
    fn static_cache_serves_matching_root_isolates_others_and_clears_on_drop_and_panic() {
        let cached_root = tmp_dir("cached");
        let other_root = tmp_dir("other");
        let f_cached = cached_root.join("a.rs");
        let f_other = other_root.join("b.rs");
        fs::write(&f_cached, "v1").unwrap();
        fs::write(&f_other, "o1").unwrap();

        with_static_cache(&cached_root, || {
            assert_eq!(&*read_to_string(&f_cached).unwrap(), "v1");
            assert_eq!(&*read_to_string(&f_other).unwrap(), "o1");

            // Mutate both files while the cache is active: cached_root serves cached v1; other_root bypasses cache.
            fs::write(&f_cached, "v2").unwrap();
            fs::write(&f_other, "o2").unwrap();
            assert_eq!(&*read_to_string(&f_cached).unwrap(), "v1");
            assert_eq!(&*read_to_string(&f_other).unwrap(), "o2");

            // Directory walk is also cached for cached_root and bypassed for other_root.
            let mut v = Vec::new();
            walk_ext(&cached_root, &["rs"], &mut v);
            assert_eq!(v.as_slice(), std::slice::from_ref(&f_cached));
            fs::write(cached_root.join("added.rs"), "new").unwrap();
            let mut v2 = Vec::new();
            walk_ext(&cached_root, &["rs"], &mut v2);
            assert_eq!(v2.as_slice(), std::slice::from_ref(&f_cached), "cached walk keeps initial snapshot");

            // Per-root extra and per-file derived values compute once inside the scope.
            let extra_runs = AtomicUsize::new(0);
            let e1 = get_or_init_extra(&cached_root, "test_extra", || {
                extra_runs.fetch_add(1, Ordering::SeqCst);
                42usize
            });
            let e2 = get_or_init_extra(&cached_root, "test_extra", || {
                extra_runs.fetch_add(1, Ordering::SeqCst);
                99usize
            });
            assert_eq!((*e1, *e2, extra_runs.load(Ordering::SeqCst)), (42, 42, 1));
            let eo = get_or_init_extra(&other_root, "test_extra", || 7usize);
            assert_eq!(*eo, 7);

            let derived_runs = AtomicUsize::new(0);
            let d1 = get_or_init_derived(&f_cached, "test_derived", || {
                derived_runs.fetch_add(1, Ordering::SeqCst);
                "derived".to_string()
            });
            let d2 = get_or_init_derived(&f_cached, "test_derived", || {
                derived_runs.fetch_add(1, Ordering::SeqCst);
                "again".to_string()
            });
            assert_eq!((d1.as_str(), d2.as_str(), derived_runs.load(Ordering::SeqCst)), ("derived", "derived", 1));
        });

        // After drop, fresh reads see v2 and the added file.
        assert_eq!(&*read_to_string(&f_cached).unwrap(), "v2");
        let mut after = Vec::new();
        walk_ext(&cached_root, &["rs"], &mut after);
        assert_eq!(after.len(), 2);

        // Guard cleans up even when the closure panics.
        let panicked = std::panic::catch_unwind(|| {
            with_static_cache(&cached_root, || {
                assert_eq!(&*read_to_string(&f_cached).unwrap(), "v2");
                fs::write(&f_cached, "v3").unwrap();
                panic!("simulated failure");
            });
        });
        assert!(panicked.is_err());
        assert_eq!(&*read_to_string(&f_cached).unwrap(), "v3");

        let _ = fs::remove_dir_all(&cached_root);
        let _ = fs::remove_dir_all(&other_root);
    }
}
