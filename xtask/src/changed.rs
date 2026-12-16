//! Git queries every command shares: the runner, the changed-file list (the working tree against a base) and the
//! `key=value` reader for the sync's records (`.synced`, which names the merge base). A leaf
//! module (it names no other xtask module), so the product build (`layout`'s rule D inputs) reaches it without
//! reaching `affected`, and an edit to `affected` keeps the product cache key (D-X.1006).
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::process::Command;

/// Runs `git` in `root`: its standard output, or an error with its standard error.
pub(crate) fn git(root: &Path, args: &[&str]) -> Result<String, String> {
    let out = Command::new("git").current_dir(root).args(args).output().map_err(|e| format!("cannot run git: {e}"))?;
    if !out.status.success() {
        return Err(format!("git {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Changed file names: the working tree against the merge base with `base`, plus untracked.
/// Without git history (a VM role tree has an empty repository), the `.changed` list the sync wrote.
pub(crate) fn changed_files(root: &Path, base: &str) -> Result<Vec<String>, String> {
    if git(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        let list = std::fs::read_to_string(root.join(".changed"))
            .map_err(|e| format!("no git history and no .changed list ({e}); sync with sync_tree.sh or pass --files"))?;
        let set: BTreeSet<String> = list.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
        return Ok(set.into_iter().collect());
    }
    let base = if git(root, &["rev-parse", "--verify", "--quiet", base]).is_ok() {
        base.to_string()
    } else if base == "origin/main" && git(root, &["rev-parse", "--verify", "--quiet", "main"]).is_ok() {
        "main".to_string()
    } else {
        return Err(format!("base `{base}` does not exist"));
    };
    let mb = git(root, &["merge-base", "HEAD", &base])?;
    let mut set = BTreeSet::new();
    for l in git(root, &["diff", "--name-only", mb.trim()])?.lines() {
        set.insert(l.trim().to_string());
    }
    for l in git(root, &["status", "--porcelain", "--untracked-files=all"])?.lines() {
        let Some(rest) = l.get(3..) else { continue };
        let name = rest.rsplit(" -> ").next().unwrap_or(rest).trim().trim_matches('\u{22}');
        set.insert(name.to_string());
    }
    set.retain(|s| !s.is_empty());
    Ok(set.into_iter().collect())
}

/// A `key=value` record (`.synced`, a job's tested record): each line split at its first `=`, both sides trimmed;
/// a missing or unreadable file is empty.
pub(crate) fn read_kv(p: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(p)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}
