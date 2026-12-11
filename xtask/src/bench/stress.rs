//! The stressed environment of a bench run: namespace, variables, path, descriptors, locales and threads.

use super::*;

/// The stress profiles of `bench --stress` (STRESS-ENV-AUDIT): advisory runs that put the benchmark in a
/// large, realistic environment instead of the small fixed one, to find costs that only stay low because
/// the test environment is small. Each is fixed and reproducible, needs no root and touches no system file:
/// - `env`: 2,000 extra variables of 132 bytes each (about 258 KiB) named `AAA_STRESS_nnnn`, which sort
///   before every fixed name, so a lookup of `HOME`, `PATH` or a missing name walks all of them;
/// - `path`: a `PATH` of 200 directories, the 197 first of them missing, the real three last;
/// - `fds`: 10,000 open descriptors (3 to 10002, all `/dev/null`, soft `RLIMIT_NOFILE` 16384), so the
///   benchmark's own descriptors are numbered above 10,000 (bash opens them; it may reorder the variables).
///
/// - `deep` (STRESS-ENV-AUDIT-2): `CBENCH_STRESS_DEPTH=64`: cbench_fstree builds its tree 64 directories
///   (32-byte names, about 2 KiB of path) below its scratch directory;
/// - `threads`: `CBENCH_STRESS_THREADS=64` (or the caller's `CBENCH_STRESS_THREADS`, a positive number): that many idle
///   threads, started before main (`bench/c/cbench_stress.h`);
/// - `names`: /etc/passwd and /etc/group with 50,000 users and groups appended (`stressNNNNN`, `stressgNNNNN`,
///   each group with two members), and `CBENCH_STRESS_USER` / `CBENCH_STRESS_GROUP` naming the last ones for
///   the `*_named` rows of cbench_netdb;
/// - `locale`: the host's locale archive with 500 more locale names added (`st_SNNN.UTF-8`, all copies of
///   en_US.UTF-8, so the data is stored once and only the name tables grow).
///
/// `names` and `locale` replace system files only inside an unprivileged user and mount namespace (see
/// `namespace_command`; no sudo, nothing outside the benchmark's own mount namespace changes); the generated
/// files are kept in `STRESS_DIR` and reused. They reach every benchmark, the name-service ones included, and
/// do not combine with `fds`. The other profiles are not applied to `cbench_netdb` and `cbench_nscache`: their
/// `private_shm` route rebuilds the environment.
pub(crate) const STRESS_PROFILES: [&str; 7] = ["env", "path", "fds", "names", "locale", "deep", "threads"];
pub(super) static STRESS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
/// The absolute `STRESS_DIR` of this run (set with `--stress`).
pub(super) static STRESS_AT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

pub(super) const STRESS_VARS: usize = 2000;
pub(super) const STRESS_PATH_DIRS: usize = 200;
pub(super) const STRESS_FDS: usize = 10_000;
pub(super) const STRESS_NAMES: usize = 50_000;
pub(super) const STRESS_LOCALES: usize = 500;
pub(super) const STRESS_DEPTH: usize = 64;
pub(super) const STRESS_THREADS: usize = 64;
/// Where `names` and `locale` keep their generated files (under the tree's target/, rebuilt when missing).
pub(super) const STRESS_DIR: &str = "target/niji/bench/stress";
pub(super) const STRESS_ARCHIVE: &str = "/usr/lib/locale/locale-archive";

/// `id -u` / `id -g` of the caller ("" when `id` fails: the namespace command then fails visibly).
pub(super) fn own_id(flag: &str) -> String {
    Command::new("id").arg(flag).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default()
}

/// The `names` / `locale` route: `unshare -r -m` makes the caller root of a new user namespace with a private
/// mount namespace (unprivileged; no sudo); there the generated files are bind-mounted over the system ones
/// (`binds`: source, target; source `tmpfs` mounts a private tmpfs, as `private_shm` does for /dev/shm). A
/// nested `unshare -U` then maps the caller's own uid and gid back, so the benchmark runs as the caller, with
/// no capabilities, and sees the same files on the libniji and the glibc side. Mounts made in the namespace end
/// with it; the host's files are only read.
pub(super) fn namespace_command(binds: &[(String, String)], exe: &Path) -> Command {
    let script = r#"while [ "$1" != -- ]; do if [ "$1" = tmpfs ]; then mount -t tmpfs -o mode=1777 tmpfs "$2"; else mount --bind "$1" "$2"; fi || exit 96; shift 2; done; shift; u=$1; g=$2; shift 2; unshare -U --map-user="$u" --map-group="$g" env -u PWD -u OLDPWD -u SHLVL -u _ "$@""#;
    let mut c = crate::contain::user("unshare");
    c.args(["-r", "-m", "sh", "-c", script, "sh"]);
    for (s, d) in binds {
        c.arg(s).arg(d);
    }
    c.arg("--").arg(own_id("-u")).arg(own_id("-g")).arg(exe);
    c
}

/// The bind mounts of the `names` / `locale` profiles (None: neither is on).
pub(super) fn stress_binds(dir: &Path, shm: bool, names: bool, locale: bool) -> Option<Vec<(String, String)>> {
    let mut b = Vec::new();
    let at = |f: &str| dir.join(f).to_string_lossy().into_owned();
    if names {
        b.push((at("passwd"), "/etc/passwd".to_string()));
        b.push((at("group"), "/etc/group".to_string()));
    }
    if locale {
        b.push((at("locale-archive"), STRESS_ARCHIVE.to_string()));
    }
    if b.is_empty() {
        return None;
    }
    if shm {
        b.push(("tmpfs".to_string(), "/dev/shm".to_string()));
    }
    Some(b)
}

/// The host's file with `n` generated lines appended (the system entries keep their places: root stays first).
pub(super) fn appended(host: &str, n: usize, line: impl Fn(usize) -> String) -> Result<String, String> {
    let mut t = fs::read_to_string(host).map_err(|e| format!("--stress names: {host}: {e}"))?;
    if !t.is_empty() && !t.ends_with('\n') {
        t.push('\n');
    }
    for k in 0..n {
        t.push_str(&line(k));
        t.push('\n');
    }
    Ok(t)
}

/// Build the generated files of the `names` and `locale` profiles in `dir` (kept when present).
pub(super) fn prepare_stress(dir: &Path, list: &[String]) -> Result<(), String> {
    let has = |p: &str| list.iter().any(|s| s == p);
    fs::create_dir_all(dir).map_err(|e| format!("--stress: {}: {e}", dir.display()))?;
    let write = |name: &str, text: &str| -> Result<(), String> {
        let tmp = dir.join(format!("{name}.tmp"));
        fs::write(&tmp, text).and_then(|_| fs::rename(&tmp, dir.join(name))).map_err(|e| format!("--stress: {name}: {e}"))
    };
    if has("names") && !(dir.join("passwd").is_file() && dir.join("group").is_file()) {
        let n = STRESS_NAMES;
        write("passwd", &appended("/etc/passwd", n, |k| format!("stress{k:05}:x:{}:{}:Stress user {k:05}:/home/stress{k:05}:/bin/sh", 200_000 + k, 200_000 + k))?)?;
        write("group", &appended("/etc/group", n, |k| format!("stressg{k:05}:x:{}:stress{k:05},stress{:05}", 200_000 + k, (k + 1) % n))?)?;
    }
    if has("locale") && !dir.join("locale-archive").is_file() {
        build_locale_archive(dir)?;
    }
    Ok(())
}

/// The host archive plus `STRESS_LOCALES` names, all of them en_US.UTF-8 compiled once by the host's localedef
/// (the names are directories of symbolic links to that one compiled locale).
pub(super) fn build_locale_archive(dir: &Path) -> Result<(), String> {
    let work = dir.join("locale-build");
    let _ = fs::remove_dir_all(&work);
    let arch = work.join("root/usr/lib/locale");
    fs::create_dir_all(&arch).map_err(|e| format!("--stress locale: {e}"))?;
    fs::copy(STRESS_ARCHIVE, arch.join("locale-archive")).map_err(|e| format!("--stress locale: {STRESS_ARCHIVE}: {e}"))?;
    let en = work.join("en_US.UTF-8");
    // A path with a slash is an output directory; -c writes it despite warnings (exit 1).
    let st = Command::new("localedef").args(["-c", "-i", "en_US", "-f", "UTF-8", "--no-archive"]).arg(&en).status().map_err(|e| format!("--stress locale: localedef: {e}"))?;
    if st.code().is_none_or(|c| c > 1) || !en.join("LC_CTYPE").is_file() {
        return Err(format!("--stress locale: localedef -i en_US -f UTF-8 failed ({st})"));
    }
    let parts: Vec<_> = fs::read_dir(&en).map_err(|e| format!("--stress locale: {e}"))?.filter_map(|e| e.ok().map(|e| e.file_name())).collect();
    let mut names = Vec::new();
    for k in 0..STRESS_LOCALES {
        let d = work.join(format!("st_S{k:03}.UTF-8"));
        fs::create_dir(&d).map_err(|e| format!("--stress locale: {e}"))?;
        for p in &parts {
            std::os::unix::fs::symlink(en.join(p), d.join(p)).map_err(|e| format!("--stress locale: {e}"))?;
        }
        names.push(d);
    }
    let st = Command::new("localedef").arg(format!("--prefix={}", work.join("root").display())).arg("--add-to-archive").args(&names).status().map_err(|e| format!("--stress locale: localedef: {e}"))?;
    if !st.success() {
        return Err(format!("--stress locale: localedef --add-to-archive failed ({st})"));
    }
    fs::rename(arch.join("locale-archive"), dir.join("locale-archive")).map_err(|e| format!("--stress locale: {e}"))?;
    let _ = fs::remove_dir_all(&work);
    Ok(())
}

/// The `threads` profile's thread count: [`STRESS_THREADS`], or `CBENCH_STRESS_THREADS` from the
/// caller's environment when it holds a positive number (STDIO-MT-FPUTS-2: a cost curve over the
/// thread count; the benchmark's own environment is cleared, so the caller's value never reached it).
pub(super) fn stress_threads() -> usize {
    std::env::var("CBENCH_STRESS_THREADS").ok().and_then(|v| v.parse().ok()).filter(|&n| n > 0).unwrap_or(STRESS_THREADS)
}

pub(super) fn stress_command(name: &str, exe: &Path, stress: &[String], tunables: Option<&str>) -> Command {
    stress_command_in(STRESS_AT.get().map_or(Path::new(STRESS_DIR), |p| p.as_path()), name, exe, stress, tunables)
}

/// `tunables` is the `--tunables` value, passed in explicitly (not read from the process-global `TUNABLES` here),
/// so a test builds a command from its own arguments and no other test can change the result.
pub(super) fn stress_command_in(dir: &Path, name: &str, exe: &Path, stress: &[String], tunables: Option<&str>) -> Command {
    let shm = matches!(name, "cbench_netdb" | "cbench_nscache");
    let has = |p: &str| stress.iter().any(|s| s == p);
    let on = |p: &str| !shm && has(p);
    let binds = stress_binds(dir, shm, has("names"), has("locale"));
    let mut c = if let Some(b) = &binds {
        namespace_command(b, exe)
    } else if shm {
        private_shm(exe, tunables)
    } else if on("fds") {
        let mut c = Command::new("bash");
        let script = format!("ulimit -n 16384 || exit 97; for ((i = 3; i < {}; i++)); do eval \"exec $i</dev/null\" || exit 98; done; exec env -u PWD -u OLDPWD -u SHLVL -u _ \"$@\"", STRESS_FDS + 3);
        c.args(["-c", &script, "bash"]).arg(exe);
        c
    } else {
        Command::new(exe)
    };
    // BENCH-FIXED-ENV: the benchmark sees only `BENCH_ENV`, never the caller's environment (build-tree
    // paths in it moved the environment-sensitive instruction counts with the directory a job ran from).
    // The same command runs the libniji and the host (glibc) side, so the comparison stays fair.
    c.env_clear();
    c.envs(BENCH_ENV);
    // BENCH-TUNABLES: the one caller setting that is passed on (`--tunables <value>`, or the caller's own
    // GLIBC_TUNABLES, `resolve_tunables`, D-X.39): both sides read it, so a forced dispatch level is the same.
    if let Some(t) = tunables {
        c.env("GLIBC_TUNABLES", t);
    }
    if on("env") {
        // 15 + 1 + 116 = 132 bytes per entry.
        let value = "x".repeat(116);
        for k in 0..STRESS_VARS {
            c.env(format!("AAA_STRESS_{k:04}"), &value);
        }
    }
    if on("path") {
        let mut dirs: Vec<String> = (0..STRESS_PATH_DIRS - 3).map(|k| format!("/nonexistent/stress/dir{k:03}")).collect();
        dirs.push(BENCH_ENV[0].1.to_string());
        c.env("PATH", dirs.join(":"));
    }
    if on("deep") {
        c.env("CBENCH_STRESS_DEPTH", STRESS_DEPTH.to_string());
    }
    if on("threads") {
        c.env("CBENCH_STRESS_THREADS", stress_threads().to_string());
    }
    if has("names") {
        c.env("CBENCH_STRESS_USER", format!("stress{:05}", STRESS_NAMES - 1));
        c.env("CBENCH_STRESS_GROUP", format!("stressg{:05}", STRESS_NAMES - 1));
    }
    // A targeted bench (BENCH-AFF): the binary times only these rows (`bench/c/cbench_rows.h`).
    if let Some(list) = ROW_ENV.get().and_then(|m| m.get(name)) {
        c.env("CBENCH_ROWS", list);
    }
    c
}
