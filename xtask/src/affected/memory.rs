//! What a bounded run knows about memory: each step's measured peak (sampled from its process tree, recorded in
//! [`STEP_PEAKS`]), the memory a step is planned at ([`step_estimate`]), whether one more step fits the run's room
//! ([`admits`]), a step stopped by the memory cap ([`cap_stop`]: named as tooling, its failing tests still shown), and the marker
//! that makes the next run distrust what a stopped run was building ([`BUILD_MARKER`]).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// The file (under `target/`) of each step's last measured peak, one `<bytes>\t<key>` line per step label
/// (`step_time_key`). A run plans its steps' memory from it and rewrites it at its end.
pub(crate) const STEP_PEAKS: &str = "affected-step-peaks.tsv";

/// The memory a step never measured is planned at: the products build, the largest step measured when slots were
/// sized by count (`STEP_BYTES`).
pub(crate) const UNMEASURED_BYTES: u64 = super::STEP_BYTES;

/// How often a running step's process tree is sampled.
const SAMPLE: Duration = Duration::from_millis(200);

/// The peaks measured in this process, by step label ([`run_watched`] adds them, the run records them).
static MEASURED: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());

/// `<bytes>\t<key>` lines; a malformed line is left out (a damaged file plans with the fallback, never fails a run).
pub(crate) fn parse_peaks(text: &str) -> BTreeMap<String, u64> {
    text.lines().filter_map(|l| l.split_once('\t')).filter_map(|(b, k)| Some((k.to_string(), b.parse().ok()?))).filter(|(k, _): &(String, u64)| !k.is_empty()).collect()
}

/// The memory step `key` is planned at: its last measured peak with a quarter of headroom, or
/// [`UNMEASURED_BYTES`] when it was never measured.
pub(crate) fn step_estimate(peaks: &BTreeMap<String, u64>, key: &str) -> u64 {
    peaks.get(key).map_or(UNMEASURED_BYTES, |p| p.saturating_add(p / 4))
}

/// Whether a step planned at `est` bytes may start beside steps planned at `reserved` bytes in all, under `room`
/// (unknown: the slot count alone decides). With nothing running a step always starts (a step larger than the room
/// alone cannot be split; it runs on its own).
pub(crate) fn admits(reserved: u64, est: u64, room: Option<u64>, running: usize) -> bool {
    running == 0 || room.is_none_or(|r| reserved.saturating_add(est) <= r)
}

/// Add this run's measured peaks to the record at `root/target/STEP_PEAKS` (keyed by `key`), the others kept.
pub(crate) fn record_peaks(root: &Path, key: impl Fn(&str) -> String) {
    let file = root.join("target").join(STEP_PEAKS);
    let mut peaks = parse_peaks(&fs::read_to_string(&file).unwrap_or_default());
    let measured = std::mem::take(&mut *MEASURED.lock().unwrap_or_else(|e| e.into_inner()));
    if measured.is_empty() {
        return;
    }
    for (label, bytes) in measured {
        peaks.insert(key(&label), bytes);
    }
    let text: String = peaks.iter().map(|(k, b)| format!("{b}\t{k}\n")).collect();
    if let Err(e) = fs::write(&file, text) {
        println!("note: the step peaks were not recorded in {}: {e} (the next run plans its steps without them)", file.display());
    }
}

/// The peak measured for step `label` in this process, if any.
#[cfg(test)]
pub(crate) fn measured(label: &str) -> Option<u64> {
    MEASURED.lock().unwrap_or_else(|e| e.into_inner()).get(label).copied()
}

/// The anonymous memory (bytes) of process `pid` and every descendant (proc(5): `task/<tid>/children`), each
/// process's `Pss_Anon` (`smaps_rollup`: a page shared after `fork` counts once over its sharers, where `RssAnon`
/// would count it in each), `RssAnon` where the kernel has no `Pss_Anon`. A process that ends while it is read counts
/// nothing.
pub(crate) fn tree_anon(pid: u32) -> u64 {
    let (mut stack, mut seen, mut sum) = (vec![pid], BTreeSet::new(), 0u64);
    while let Some(p) = stack.pop() {
        if !seen.insert(p) {
            continue;
        }
        let kb = |file: &str, key: &str| fs::read_to_string(format!("/proc/{p}/{file}")).ok()?.lines().find_map(|l| l.strip_prefix(key)).and_then(|v| v.trim().strip_suffix("kB")).and_then(|v| v.trim().parse::<u64>().ok());
        sum += kb("smaps_rollup", "Pss_Anon:").or_else(|| kb("status", "RssAnon:")).unwrap_or(0) * 1024;
        for t in fs::read_dir(format!("/proc/{p}/task")).into_iter().flatten().flatten() {
            let kids = fs::read_to_string(t.path().join("children")).unwrap_or_default();
            stack.extend(kids.split_whitespace().filter_map(|k| k.parse::<u32>().ok()));
        }
    }
    sum
}

/// The `oom_kill` count of this process's own cgroup (v2) `memory.events`, read through `read`: the processes of
/// that cgroup and those below it (this run's steps) killed by an OOM killer. An ancestor's count is never read: it is
/// hierarchical, so it holds its other children's kills (another gate on the host). Unreadable: 0, so a failure
/// stays the change's.
pub(crate) fn oom_kills(proc_self_cgroup: &str, read: &dyn Fn(&str) -> Option<String>) -> u64 {
    let Some(path) = proc_self_cgroup.lines().find_map(|l| l.strip_prefix("0::")).map(|p| p.trim().trim_end_matches('/')) else { return 0 };
    if !path.is_empty() && !path.starts_with('/') {
        return 0;
    }
    let events = read(&format!("/sys/fs/cgroup{path}/memory.events")).unwrap_or_default();
    events.lines().find_map(|l| l.strip_prefix("oom_kill ")).and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0)
}

fn own_oom_kills() -> u64 {
    let read = |p: &str| fs::read_to_string(p).ok();
    oom_kills(&read("/proc/self/cgroup").unwrap_or_default(), &read)
}

/// Run `cmd` to its end, sampling its process tree's anonymous memory ([`tree_anon`]): its status, its peak (also
/// kept for the run's record under `label`) and how many processes the memory cap killed while it ran.
pub(crate) fn run_watched(label: &str, cmd: &mut Command) -> std::io::Result<(ExitStatus, u64, u64)> {
    run_watched_with(label, cmd, &own_oom_kills)
}

/// [`run_watched`] with the OOM kill count read through `kills` (before and after the step).
pub(crate) fn run_watched_with(label: &str, cmd: &mut Command, kills: &dyn Fn() -> u64) -> std::io::Result<(ExitStatus, u64, u64)> {
    let before = kills();
    let mut child = cmd.spawn()?;
    let mut peak = 0;
    let status = loop {
        if let Some(s) = child.try_wait()? {
            break s;
        }
        peak = peak.max(tree_anon(child.id()));
        std::thread::sleep(SAMPLE);
    };
    let killed = kills().saturating_sub(before);
    let mut m = MEASURED.lock().unwrap_or_else(|e| e.into_inner());
    let e = m.entry(label.to_string()).or_insert(0);
    *e = (*e).max(peak);
    Ok((status, peak, killed))
}

/// Why a step that failed was stopped by the run's tooling rather than by the change: the memory cap killed a
/// process while it ran (`killed`), or a signal ended the step's own process. `None`: an ordinary failure.
/// The reason names the cap (`room`) and the step's measured `peak`.
pub(crate) fn cap_stop(success: bool, signal: Option<i32>, killed: u64, room: Option<u64>, peak: u64) -> Option<String> {
    if success || (killed == 0 && signal.is_none()) {
        return None;
    }
    let gib = |b: u64| format!("{:.2} GiB", b as f64 / (1u64 << 30) as f64);
    let cap = room.map_or("an unreadable memory limit".to_string(), |r| format!("the {} memory cap", gib(r)));
    let how = if killed > 0 { format!("{cap} killed {killed} process(es) while it ran") } else { format!("signal {} ended it (under {cap})", signal.unwrap_or(0)) };
    Some(format!("TOOLING, not the change: {how}; the step's measured peak was {} (recorded: the next run plans it so)", gib(peak)))
}

/// Mark the build of the run under `root` untrusted: its step `label` was stopped mid-way. The run's own
/// [`BUILD_MARKER`] records it (a `stopped\t<label>` line), so the marker stays for the next run; with no marker
/// (a step run outside [`distrust_stopped_build`]) there is no run build to distrust.
pub(crate) fn mark_stopped(root: &Path, label: &str) {
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().append(true).open(root.join("target").join(BUILD_MARKER)) {
        let _ = writeln!(f, "{STOPPED}{label}");
    }
}

/// The marker line prefix of a stopped step ([`mark_stopped`]).
const STOPPED: &str = "stopped\t";

/// The marker (under `target/`) a run writes before it builds and removes when it ended with nothing stopped. Found at
/// the start of a run (its writer was killed, or one of its steps was stopped), the artifacts written since it was
/// written are not trusted: cargo may take a half-written one as fresh.
pub(crate) const BUILD_MARKER: &str = "affected-build-in-progress";

/// The workspace library crates (`names`, with `-`) whose `deps/lib<name>-*.rlib` under `target_dir/<profile>` was
/// written at or after `since`: the ones a stopped build may have left half-written.
pub(crate) fn written_since(target_dir: &Path, names: &[String], since: SystemTime) -> Vec<String> {
    let mut out = BTreeSet::new();
    for profile in fs::read_dir(target_dir).into_iter().flatten().flatten() {
        for f in fs::read_dir(profile.path().join("deps")).into_iter().flatten().flatten() {
            let file = f.file_name().to_string_lossy().into_owned();
            let Some(stem) = file.strip_prefix("lib").and_then(|s| s.strip_suffix(".rlib")).and_then(|s| s.rsplit_once('-')).map(|(n, _)| n) else { continue };
            let Some(name) = names.iter().find(|n| n.replace('-', "_") == stem) else { continue };
            if f.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= since) {
                out.insert(name.clone());
            }
        }
    }
    out.into_iter().collect()
}

/// At the start of a run: when the last run left [`BUILD_MARKER`], `cargo clean -p` each workspace crate it may have
/// left half-built ([`written_since`] the marker), and say so; then write a fresh marker. `Err` when a clean failed.
pub(crate) fn distrust_stopped_build(root: &Path, cargo: &str, names: &[String]) -> Result<(), String> {
    let target = root.join("target");
    let marker = target.join(BUILD_MARKER);
    if let Ok(text) = fs::read_to_string(&marker) {
        let (since, why) = marker_read(&text);
        let suspect = written_since(&target, names, since);
        println!("note: the last run was stopped mid-way ({why}): cleaning what it built: {}", if suspect.is_empty() { "nothing".to_string() } else { suspect.join(", ") });
        for c in &suspect {
            let ok = Command::new(cargo).args(["clean", "-p", c]).current_dir(root).status().is_ok_and(|s| s.success());
            if !ok {
                return Err(format!("`cargo clean -p {c}` failed: the stopped run's artifacts of {c} are not trusted"));
            }
        }
    }
    let _ = fs::create_dir_all(&target);
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // Every marker line ends in a newline: `mark_stopped` appends whole lines after it.
    fs::write(&marker, format!("{now}\trun {} did not end\n", std::process::id())).map_err(|e| format!("cannot write {}: {e}", marker.display()))
}

/// The marker's text: when its run started (first line `<unix seconds>\t<why>`; unreadable: the epoch, so every
/// artifact is suspect) and why it is distrusted (its stopped steps, else the first line's reason).
pub(crate) fn marker_read(text: &str) -> (SystemTime, String) {
    let first = text.lines().next().unwrap_or("").trim();
    let (secs, why) = first.split_once('\t').unwrap_or(("", first));
    let since = secs.parse::<u64>().map_or(SystemTime::UNIX_EPOCH, |s| SystemTime::UNIX_EPOCH + Duration::from_secs(s));
    let stopped = marker_stopped(text);
    (since, if stopped.is_empty() { why.to_string() } else { format!("stopped steps: {}", stopped.join(", ")) })
}

/// The steps [`mark_stopped`] recorded in the marker's text.
fn marker_stopped(text: &str) -> Vec<&str> {
    text.lines().filter_map(|l| l.strip_prefix(STOPPED)).collect()
}

/// At the end of a run: remove [`BUILD_MARKER`] unless a step of this run was stopped ([`mark_stopped`]); then it
/// stays, and the next run cleans what this one built.
pub(crate) fn end_build(root: &Path) {
    let marker: PathBuf = root.join("target").join(BUILD_MARKER);
    let text = fs::read_to_string(&marker).unwrap_or_default();
    let stopped = marker_stopped(&text);
    if stopped.is_empty() {
        let _ = fs::remove_file(marker);
    } else {
        println!("note: {} stopped mid-way: the next run cleans what this run built", stopped.join(", "));
    }
}
