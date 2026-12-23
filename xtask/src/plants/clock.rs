//! A time limit for one plants command that charges it only for the time it could run (D-X.232, D-X.238): every
//! poll adds the wall time less what the run lost waiting for a CPU held by other work. A hang that sleeps asks for
//! no CPU and is charged in full; one that spins is charged for the CPU share it gets; a run starved by a busy host
//! is charged about the time it would have taken on an idle one.
//!
//! The loss is read from a cgroup made for the run, `cpu.pressure` "full" (the kernel combines it per CPU: on each,
//! every task of the run there runnable and none running, so the run's own tasks queuing for each other are
//! charged). Without such a cgroup it comes from the run's process group, per thread `schedstat` ([`charge`]; read
//! through `spectest::elapsed`, shared with the tests' time bounds). A wall-clock backstop of [`BACKSTOP`] times the
//! limit ends, unjudged, a run whose losses never let it reach the limit. Either way the run's threads' summed
//! `schedstat` wait for a CPU is measured too and returned with the charge (D-X.275).

use spectest::elapsed::{full_total, group_members, group_tasks, schedstat, Tasks};
use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// How often the clock is read.
const POLL: Duration = Duration::from_millis(200);
/// After TERM at the limit, how long the run has before KILL.
const GRACE: Duration = Duration::from_secs(10);
/// After KILL, how long the run may take to go before that is an error (a task in uninterruptible sleep).
const KILLED: Duration = Duration::from_secs(10);
/// The wall-clock backstop, in multiples of the limit.
pub const BACKSTOP: u32 = 10;

/// Where the run's waits are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// `cpu.pressure` of a cgroup made for the run.
    Cgroup,
    /// `schedstat` of the threads of the run's process group.
    ProcessGroup,
}

/// How a run ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// It exited: its status, or 128 + the signal that ended it.
    Exited(i32),
    /// It was charged its limit and ended.
    Limit,
}

#[derive(Debug, Clone, Copy)]
pub struct Run {
    /// How it ended; `None` when it was not judged: ended at the backstop before it was charged its limit.
    pub end: Option<End>,
    pub source: Source,
    /// Wall time measured, the part of it the run was charged, and its threads' summed wait for a CPU in it (thread
    /// seconds, from `schedstat` for either source), in seconds.
    pub wall: f64,
    pub counted: f64,
    pub waited: f64,
    pub limit: Duration,
    /// Its wall-clock backstop, in multiples of the limit.
    pub backstop: u32,
}

impl Run {
    /// How it ended, or why it was not judged, with what was measured.
    pub fn judged(&self) -> Result<End, String> {
        let Run { source, wall, counted, waited, limit, backstop, .. } = *self;
        self.end.ok_or_else(|| {
            format!("not judged: charged {counted:.2} s of its {} s limit in {wall:.1} s, its threads waited {waited:.1} s for a CPU ({source:?}), it was ended at the backstop ({backstop} x the limit); rerun on a quieter host", limit.as_secs_f64())
        })
    }
}

/// A command for `argv` that waits for [`run`] to place it before it starts; its stdin is `/dev/null`.
pub fn command(argv: &[String]) -> Command {
    let mut c = Command::new("sh");
    c.args(["-c", "read -r _; exec \"$@\" </dev/null", "sh"]).args(argv).stdin(Stdio::piped()).process_group(0);
    c
}

/// Run `cmd` (made by [`command`]) under `limit`, its waits read from `want` or, when that is the cgroup and none can
/// be made, from the process group; [`Run::end`] says when it reached the backstop (not judged). An error when it
/// could not be run or ended.
pub fn run(cmd: Command, limit: Duration, want: Source) -> Result<Run, String> {
    run_until(cmd, limit, want, BACKSTOP)
}

/// [`run`] with a wall-clock backstop of `backstop` times the limit: it judges a run that gets more than
/// 1/`backstop` of a CPU.
fn run_until(mut cmd: Command, limit: Duration, want: Source, backstop: u32) -> Result<Run, String> {
    let mut child = cmd.spawn().map_err(|e| format!("cannot run {cmd:?}: {e}"))?;
    let pid = child.id();
    let cgroup = if want == Source::Cgroup { Cgroup::make(pid) } else { None };
    let source = if cgroup.is_some() { Source::Cgroup } else { Source::ProcessGroup };
    if let Some(mut gate) = child.stdin.take() {
        let _ = gate.write_all(b"\n");
    }
    let mut waits = Waits { cgroup: cgroup.as_ref().map(|c| c.dir.clone()), pgid: pid, tasks: HashMap::new(), full: 0 };
    waits.sample(Duration::ZERO);
    let start = Instant::now();
    let (mut last, mut counted, mut waited) = (start, Duration::ZERO, Duration::ZERO);
    let end = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break Some(End::Exited(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))));
        }
        std::thread::sleep(POLL.min(limit.saturating_sub(counted)).max(Duration::from_millis(10)));
        let now = Instant::now();
        let wall = now - last;
        last = now;
        let (charged, queued) = waits.sample(wall);
        counted += charged;
        waited += queued;
        if counted >= limit {
            break Some(End::Limit);
        }
        if now - start >= limit * backstop {
            break None;
        }
    };
    let stopped = if matches!(end, Some(End::Exited(_))) { Ok(()) } else { stop(&mut child, pid) };
    let ended = end_group(pid);
    drop(cgroup);
    stopped?;
    ended?;
    // The wall time to the last sample: the window `counted` and `waited` were measured over.
    let wall = (last - start).as_secs_f64();
    Ok(Run { end, source, wall, counted: counted.as_secs_f64(), waited: waited.as_secs_f64(), limit, backstop })
}

/// TERM group `pgid` led by `child`, KILL after [`GRACE`]; an error when it is still there [`KILLED`] after that.
fn stop(child: &mut Child, pgid: u32) -> Result<(), String> {
    signal_group(pgid, "-TERM");
    let since = Instant::now();
    let mut killed = false;
    while child.try_wait().map_err(|e| e.to_string())?.is_none() {
        if !killed && since.elapsed() >= GRACE {
            killed = signal_group(pgid, "-KILL");
        }
        if since.elapsed() >= GRACE + KILLED {
            return Err(format!("the run did not end within {} s of KILL", KILLED.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

pub(super) fn signal_group(pgid: u32, sig: &str) -> bool {
    Command::new("kill").args([sig, "--"]).arg(format!("-{pgid}")).stdout(Stdio::null()).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

/// How long a process left in the group has after TERM before KILL.
const GROUP_GRACE: Duration = Duration::from_millis(300);

/// End every process left in group `pgid` and return once none is alive: [`end_group_in`] `/proc`.
pub fn end_group(pgid: u32) -> Result<(), String> {
    end_group_in(Path::new("/proc"), pgid, KILLED)
}

/// TERM group `pgid` (an empty group just gets ESRCH), then KILL it after [`GROUP_GRACE`] (retried until sent); return
/// once `proc` shows no live member ([`group_members`]). An error when members are still alive, or the group could
/// not be read, `killed` after KILL: a group never read is never reported ended.
fn end_group_in(proc: &Path, pgid: u32, killed: Duration) -> Result<(), String> {
    let termed = signal_group(pgid, "-TERM");
    let since = Instant::now();
    let mut kill_sent = false;
    loop {
        let left = group_members(proc, pgid).map(|m| m.iter().filter(|m| m.live).map(|m| m.pid).collect::<Vec<_>>());
        if left.as_ref().is_ok_and(Vec::is_empty) {
            return Ok(());
        }
        if !kill_sent && since.elapsed() >= GROUP_GRACE {
            kill_sent = signal_group(pgid, "-KILL");
        }
        if since.elapsed() >= GROUP_GRACE + killed {
            let s = killed.as_secs();
            return Err(match left {
                Ok(left) => format!("processes {left:?} of the run's group {pgid} were still alive {s} s after KILL"),
                Err(e) => format!(
                    "the run's group {pgid} could not be read (TERM sent: {termed}, KILL sent: {kill_sent}): {e}"
                ),
            });
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A child of this process's cgroup holding one run; removed (its processes killed) when dropped.
struct Cgroup {
    dir: PathBuf,
}

impl Cgroup {
    fn make(pid: u32) -> Option<Cgroup> {
        let own = fs::read_to_string("/proc/self/cgroup").ok()?;
        let path = own.lines().find_map(|l| l.strip_prefix("0::"))?;
        let dir = PathBuf::from(format!("/sys/fs/cgroup{}/plants-run-{pid}", path.trim_end_matches('/')));
        fs::create_dir(&dir).ok()?;
        let cg = Cgroup { dir };
        let full = fs::read_to_string(cg.dir.join("cpu.pressure")).is_ok_and(|t| t.lines().any(|l| l.starts_with("full ")));
        (full && fs::write(cg.dir.join("cgroup.procs"), pid.to_string()).is_ok()).then_some(cg)
    }
}

impl Drop for Cgroup {
    fn drop(&mut self) {
        let _ = fs::write(self.dir.join("cgroup.kill"), "1");
        for _ in 0..100 {
            if fs::remove_dir(&self.dir).is_ok() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("plants: note: cannot remove the run's cgroup {}", self.dir.display());
    }
}

/// The run's waits for a CPU, from one sample to the next.
struct Waits {
    /// The run's cgroup directory, when it has one.
    cgroup: Option<PathBuf>,
    pgid: u32,
    /// Per thread of the run: run and run-delay nanoseconds at the previous sample, and delay carried ([`poll`]).
    tasks: HashMap<u32, (u64, u64, u64)>,
    /// The cgroup's "full" total, microseconds, at the previous sample.
    full: u64,
}

impl Waits {
    /// The part of the last `wall` to charge the run, and its threads' summed wait for a CPU in it. The threads are
    /// the cgroup's or, without one, the process group's.
    fn sample(&mut self, wall: Duration) -> (Duration, Duration) {
        let (now, cpus) = match &self.cgroup {
            Some(dir) => (cgroup_tasks(dir), 1),
            None => group_tasks(self.pgid),
        };
        let (mut ran, mut waited, mut next) = (0u64, 0u64, HashMap::new());
        for (tid, &(r, w)) in &now {
            let (r0, w0, c0) = self.tasks.get(tid).copied().unwrap_or((0, 0, 0));
            let (dr, dw, carry) = poll(r.saturating_sub(r0), w.saturating_sub(w0) + c0, wall);
            ran += dr;
            waited += dw;
            next.insert(*tid, (r, w, carry));
        }
        self.tasks = next;
        let (ran, waited) = (Duration::from_nanos(ran), Duration::from_nanos(waited));
        let charged = match &self.cgroup {
            Some(dir) => {
                let total = fs::read_to_string(dir.join("cpu.pressure")).ok().and_then(|t| full_total(&t)).unwrap_or(self.full);
                let d = total.saturating_sub(self.full);
                self.full = total;
                wall - Duration::from_micros(d).min(wall)
            }
            None => charge(wall, ran, waited, cpus),
        };
        (charged, waited)
    }
}

/// Run and run-delay nanoseconds of every thread in cgroup `dir` (`cgroup.threads`); a thread gone meanwhile is left out.
fn cgroup_tasks(dir: &Path) -> Tasks {
    let tids = fs::read_to_string(dir.join("cgroup.threads")).unwrap_or_default();
    tids.lines().filter_map(|t| t.trim().parse::<u32>().ok()).filter_map(|t| Some((t, schedstat(&fs::read_to_string(format!("/proc/{t}/schedstat")).ok()?)))).collect()
}

/// The part of `wall` to charge a run whose threads, in it, ran `ran` and waited for a CPU `waited` in total, on
/// `cpus` CPUs: `wall` less the lesser of `waited` and the share of `wall` the run's demand went unserved. Its demand is
/// what its threads asked for, `ran + waited`, up to `cpus` for all of `wall` (beyond that its threads queue for each
/// other, which is charged). One thread is charged `wall - waited`; N starved threads, `wall` times their CPU share.
pub fn charge(wall: Duration, ran: Duration, waited: Duration, cpus: u32) -> Duration {
    let demand = (ran + waited).min(wall * cpus.max(1));
    if demand.is_zero() || ran >= demand {
        return wall;
    }
    let (w, d) = (wall.as_nanos(), demand.as_nanos());
    let unserved = Duration::from_nanos(u64::try_from(w * (d - ran.as_nanos()) / d).unwrap_or(u64::MAX));
    wall - waited.min(unserved)
}

/// One thread over a poll of `wall`, given the run time and the run delay booked in it (plus any carried): its run time,
/// the wait to count, and the delay to carry to the next poll. Run delay is booked when a wait ends, so a wait still
/// going on at a sample shows at a later one: a poll counts at most the wall time the thread did not run.
pub fn poll(ran: u64, booked: u64, wall: Duration) -> (u64, u64, u64) {
    let room = u64::try_from(wall.as_nanos()).unwrap_or(u64::MAX).saturating_sub(ran);
    let waited = booked.min(room);
    (ran, waited, booked - waited)
}

#[cfg(test)]
mod tests {
    // no spec clause (developer tooling): the plants limit charges a run only for the time it could run.
    use super::*;

    /// The first `n` CPUs this process may use, or fewer when it has fewer.
    fn cpus(n: usize) -> Vec<String> {
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let list = status.lines().find_map(|l| l.strip_prefix("Cpus_allowed_list:")).unwrap().trim().to_string();
        let mut out = Vec::new();
        for part in list.split(',') {
            let (a, b) = part.split_once('-').unwrap_or((part, part));
            out.extend((a.parse::<usize>().unwrap()..=b.parse::<usize>().unwrap()).map(|c| c.to_string()));
        }
        out.truncate(n);
        out
    }

    /// The first CPU this process may use.
    fn first_cpu() -> String {
        cpus(1).remove(0)
    }

    /// `n` spinners on `cpu`, ended when dropped.
    struct Hogs(Vec<std::process::Child>);
    impl Drop for Hogs {
        fn drop(&mut self) {
            for h in &mut self.0 {
                let _ = h.kill();
                let _ = h.wait();
            }
        }
    }
    fn hogs(cpu: &str, n: usize) -> Hogs {
        use std::io::Read;
        let mut kids: Vec<Child> = (0..n)
            .map(|_| {
                Command::new("taskset")
                    .args(["-c", cpu, "sh", "-c", "echo x; while :; do :; done"])
                    .stdout(Stdio::piped())
                    .spawn()
                    .unwrap()
            })
            .collect();
        // Wait until every hog is pinned to `cpu` and entering its spin loop.
        for h in &mut kids {
            let mut b = [0u8; 1];
            h.stdout.take().unwrap().read_exact(&mut b).unwrap();
        }
        Hogs(kids)
    }

    fn on(cpu: &str, script: &str) -> Command {
        command(&["taskset".into(), "-c".into(), cpu.into(), "sh".into(), "-c".into(), script.into()])
    }

    /// One process per CPU in `cpus`, each pinned to its CPU and running `script`; the command waits for all of them.
    fn workers(cpus: &[String], script: &str) -> Command {
        let each = format!("for c in {}; do taskset -c $c sh -c \"$1\" & done; wait", cpus.join(" "));
        command(&["sh".into(), "-c".into(), each, "sh".into(), script.into()])
    }

    /// The sources to test: the process group always; the cgroup when this host lets a run have one.
    fn sources() -> Vec<Source> {
        let probe = run(command(&["true".into()]), Duration::from_secs(5), Source::Cgroup).unwrap();
        if probe.source == Source::Cgroup {
            vec![Source::ProcessGroup, Source::Cgroup]
        } else {
            println!("SKIP cgroup source: no child cgroup can be made here; the process-group source is tested");
            vec![Source::ProcessGroup]
        }
    }

    /// The host-wide lock of the CPUs the tests below load (from the first). The CPUs are the host's, so the lock is
    /// too: nextest runs each test in a process of its own, and other runs of these tests on the host pin their
    /// load to the same CPUs. In `/var/tmp`, as a gated run's `/tmp` is its own.
    const CPU_LOCK: &str = "/var/tmp/niji-plants-clock-cpus.lock";

    /// Hold [`CPU_LOCK`] until dropped, so that no other test's load lands on the CPUs this one loads.
    fn own_the_cpus() -> crate::so::FileLock {
        hold(std::path::Path::new(CPU_LOCK))
    }

    /// The exclusive `flock` of `path`, made if absent, waiting for another holder; held until dropped. A lock file
    /// another user made is opened read-only (enough for `flock`).
    fn hold(path: &std::path::Path) -> crate::so::FileLock {
        use std::os::unix::fs::OpenOptionsExt;
        let p = path.display();
        let file = fs::OpenOptions::new().create(true).truncate(false).write(true).mode(0o666).open(path).or_else(|_| fs::File::open(path)).unwrap_or_else(|e| panic!("{p}: {e}"));
        crate::so::lock_file_exclusive(file, || println!("another clock test holds {p}; waiting for it")).unwrap_or_else(|e| panic!("{p}: {e}"))
    }

    fn have_taskset() -> bool {
        let ok = Command::new("taskset").args(["-c", &first_cpu(), "true"]).status().is_ok_and(|s| s.success());
        if !ok {
            println!("SKIP: no taskset(1) to share one CPU between the run and the load");
        }
        ok
    }

    /// A shell loop that exits once its process has used `ticks` hundredths of a second of CPU (user plus system).
    fn needs(ticks: u32) -> String {
        format!("while :; do read -r a < /proc/$$/stat; set -- $a; [ $(( ${{14}} + ${{15}} )) -ge {ticks} ] && exit 0; done")
    }

    const SPIN: &str = "while :; do :; done";

    /// How many times a run that was not judged (other work starved it until the backstop) is run again.
    const RERUNS: usize = 3;

    /// The backstop of the load tests' runs, in multiples of the limit: they are judged down to a fortieth of a CPU,
    /// four times less than other work on the pinned CPUs has left them (D-X.278).
    const LOADED_BACKSTOP: u32 = 40;

    /// Run `cmd` under `limit` with [`LOADED_BACKSTOP`].
    fn loaded(cmd: Command, limit: Duration, source: Source) -> Run {
        run_until(cmd, limit, source, LOADED_BACKSTOP).unwrap()
    }

    /// The run `go` makes and checks, run again up to [`RERUNS`] times while it is not judged; a failure naming each
    /// run's measured waits when it never is.
    fn until_judged(what: &str, mut go: impl FnMut() -> Run) -> (Run, End) {
        let mut not = Vec::new();
        for _ in 0..=RERUNS {
            let r = go();
            println!("{what}: {r:?}");
            match r.judged() {
                Ok(end) => return (r, end),
                Err(e) => not.push(e),
            }
        }
        panic!("{what}: not judged in {} runs: {}", not.len(), not.join("; "))
    }

    /// For a run of `n` threads that each could run all along (spinning, never sleeping): its threads ran or waited
    /// for a CPU all of `wall`, and it was charged its CPU share, so `n` x counted + waited = `n` x wall, within a poll
    /// per thread and one for the start (waits booked after the last sample) plus a tenth of `n` x counted. Judged or
    /// not. The bound scales with the charge, not the wall time, so that a starved run's small charge is checked too.
    fn charged_its_share(what: &str, n: f64, r: &Run) {
        let (got, want) = (n * r.counted + r.waited, n * r.wall);
        let tol = (n + 1.0) * POLL.as_secs_f64() + n * r.counted / 10.0;
        assert!((got - want).abs() <= tol, "{what}: {n} x counted {:.2} s + waited {:.2} s = {got:.2} s, not {n} x wall {:.2} s = {want:.2} s within {tol:.2} s: {r:?}", r.counted, r.waited, r.wall);
    }

    #[test]
    fn a_run_starved_by_other_load_is_not_ended_at_the_limit() {
        let _cpu = own_the_cpus();
        if !have_taskset() {
            return;
        }
        let cpu = first_cpu();
        for source in sources() {
            let _load = hogs(&cpu, 19);
            let (r, end) = until_judged(&format!("starved run, {source:?}"), || loaded(on(&cpu, &needs(50)), Duration::from_secs(5), source));
            assert_eq!(r.source, source);
            // At most a twentieth of the CPU: the run took longer than its limit, so a wall-clock limit would end it.
            assert!(r.wall > 5.0, "{source:?}: the load did not starve the run: {r:?}");
            assert!(r.wall - r.counted >= 1.0, "{source:?}: the run's waits were not read: {r:?}");
            assert_eq!(end, End::Exited(0), "{source:?}: {r:?}");
        }
    }

    #[test]
    fn a_run_of_many_processes_is_charged_its_cpu_share_under_load() {
        let _cpu = own_the_cpus();
        if !have_taskset() {
            return;
        }
        let cpus = cpus(4);
        if cpus.len() < 4 {
            println!("SKIP: {} CPUs here; four workers, each sharing its own CPU with the load, need four", cpus.len());
            return;
        }
        for source in sources() {
            // Two spinners per worker CPU: each worker gets about a third of its CPU and needs 1.5 s of it, so the
            // run takes about 4.5 s and is charged about 1.5 s.
            let load: Vec<Hogs> = cpus.iter().map(|c| hogs(c, 2)).collect();
            let what = format!("starved run of four processes, {source:?}");
            let (r, end) = until_judged(&what, || loaded(workers(&cpus, &needs(150)), Duration::from_secs(3), source));
            assert_eq!(r.source, source);
            assert!(r.wall > 3.0, "{source:?}: the load did not starve the run: {r:?}");
            assert_eq!(end, End::Exited(0), "{source:?}: {r:?}");
            drop(load);
            // The same four spinning forever beside one spinner each (and whatever else the host runs there): charged
            // their CPU share of the wall time, which their measured waits account for, and ended at the limit.
            let _load: Vec<Hogs> = cpus.iter().map(|c| hogs(c, 1)).collect();
            let what = format!("spinning hang of four processes, {source:?}");
            let (_, end) = until_judged(&what, || {
                let r = loaded(workers(&cpus, SPIN), Duration::from_secs(1), source);
                charged_its_share(&what, 4.0, &r);
                r
            });
            assert_eq!(end, End::Limit, "{what}");
        }
    }

    #[test]
    fn a_sleeping_hang_is_ended_at_the_limit_under_load() {
        let _cpu = own_the_cpus();
        if !have_taskset() {
            return;
        }
        let cpu = first_cpu();
        for source in sources() {
            let _load = hogs(&cpu, 7);
            let r = run(on(&cpu, "sleep 1000 & sleep 1000 & sleep 1000"), Duration::from_secs(1), source).unwrap();
            println!("sleeping hang, {source:?}: {r:?}");
            assert_eq!(r.end, Some(End::Limit), "{source:?}: {r:?}");
        }
    }

    #[test]
    fn a_spinning_hang_with_more_processes_than_cpus_is_ended_at_the_limit() {
        let _cpu = own_the_cpus();
        if !have_taskset() {
            return;
        }
        let cpu = first_cpu();
        for source in sources() {
            // Sixteen spinners on one CPU queue for it fifteen times over: charged as waits for other work, the run
            // would be charged a sixteenth of the wall time and reach the backstop (ten times the limit) first.
            let script = format!("{SPIN} & ").repeat(15) + SPIN;
            let r = run(on(&cpu, &script), Duration::from_secs(1), source).unwrap();
            println!("spinning hang, {source:?}: {r:?}");
            assert_eq!(r.end, Some(End::Limit), "{source:?}: {r:?}");
        }
    }

    #[test]
    fn a_run_that_cannot_reach_its_limit_is_not_judged_at_the_backstop() {
        let _cpu = own_the_cpus();
        if !have_taskset() {
            return;
        }
        let cpu = first_cpu();
        for source in sources() {
            // A tenth of the CPU against a 2x backstop of a 2 s limit: charged about 0.4 s in 4 s wall.
            // Fewer hogs keep each run-queue wait short (schedstat books run delay only when a wait ends) so
            // in-flight wait lag cannot push the charge past the 2 s limit even on a loaded host.
            let _load = hogs(&cpu, 9);
            let r = run_until(on(&cpu, SPIN), Duration::from_secs(2), source, 2).unwrap();
            println!("starved spinning hang, {source:?}: {r:?}");
            assert_eq!(r.end, None, "{source:?}: judged, not ended at the backstop: {r:?}");
            assert_eq!(r.backstop, 2);
            let e = r.judged().expect_err("ended at the backstop, not judged");
            assert!(e.starts_with("not judged: ") && e.contains("backstop") && e.contains(" s for a CPU"), "{source:?}: {e}");
            // One spinner: it ran or waited for a CPU all along, its waits read from either source.
            charged_its_share(&format!("starved spinning hang, {source:?}"), 1.0, &r);
        }
    }

    #[test]
    fn charge_is_the_wall_time_less_what_other_work_took_from_the_run() {
        let ms = Duration::from_millis;
        // Sleeping: nothing asked for, all charged.
        assert_eq!(charge(ms(200), ms(0), ms(0), 8), ms(200));
        // One thread, half run, half queued: its wait is not charged; nor when it also slept.
        assert_eq!(charge(ms(200), ms(100), ms(100), 8), ms(100));
        assert_eq!(charge(ms(200), ms(50), ms(50), 8), ms(150));
        // Four threads, each a third run and two thirds queued: the run's CPU share.
        assert_eq!(charge(ms(300), ms(400), ms(800), 8), ms(100));
        // One starved thread beside threads that only sleep: its share, as alone.
        assert_eq!(charge(ms(200), ms(10), ms(190), 8), ms(10));
        // Sixteen spinners on one CPU: they queue for each other, not for other work.
        assert_eq!(charge(ms(200), ms(200), ms(3000), 1), ms(200));
        // Two threads each running half of a poll, nothing queued: all charged.
        assert_eq!(charge(ms(200), ms(200), ms(0), 8), ms(200));
        // Short waits of a mostly sleeping run: only they are not charged.
        assert_eq!(charge(ms(200), ms(1), ms(9), 8), ms(191));
        // A thread's waits booked late: what a poll cannot hold is carried, not lost.
        let n = |d: Duration| u64::try_from(d.as_nanos()).unwrap();
        assert_eq!(poll(n(ms(5)), n(ms(234)), ms(200)), (n(ms(5)), n(ms(195)), n(ms(39))));
        assert_eq!(poll(n(ms(3)), n(ms(117)) + n(ms(39)), ms(200)), (n(ms(3)), n(ms(156)), 0));
    }

    #[test]
    fn the_cpus_loaded_by_one_test_process_are_held_from_every_other() {
        // A lock file of this test alone: the CPUs' own may be held by another run, which would hide a lock not taken.
        let path = std::env::temp_dir().join(format!("niji-plants-clock-lock-test-{}", std::process::id()));
        let held = hold(&path);
        // Another process (as nextest runs each test, or another run on the host) cannot take it meanwhile.
        let other = Command::new("flock").arg("-n").arg(&path).arg("true").status();
        drop(held);
        let _ = fs::remove_file(&path);
        match other {
            Ok(s) => assert_eq!(s.code(), Some(1), "another process took {} while this test held it", path.display()),
            Err(e) => println!("SKIP: no flock(1) to try the lock from another process: {e}"),
        }
    }

    // no spec clause (developer tooling): the step's group cleanup signals the group before it reads it, and a group it
    // cannot read is an error, never "none left".
    #[test]
    fn a_group_that_cannot_be_read_is_signalled_and_reported_not_ended() {
        let mut child = Command::new("sleep").arg("300").process_group(0).spawn().unwrap();
        let pgid = child.id();
        let missing = std::env::temp_dir().join(format!("niji-plants-no-proc-{}", std::process::id()));
        let e = end_group_in(&missing, pgid, Duration::ZERO);
        // The TERM sent first (fatal when sent), not the KILL after the grace or this one, ended the process.
        signal_group(pgid, "-KILL");
        let status = child.wait().unwrap();
        let e = e.expect_err("a group that could not be read was reported ended");
        assert!(e.contains("could not be read") && e.contains(&missing.display().to_string()), "{e}");
        assert_eq!(status.signal(), Some(15), "the group was not sent TERM before it was read: {status:?}; {e}");
    }

    #[test]
    fn full_total_reads_the_full_line() {
        let t = "some avg10=0.00 avg60=0.00 avg300=0.00 total=900\nfull avg10=0.00 avg60=0.00 avg300=0.00 total=287\n";
        assert_eq!(full_total(t), Some(287));
        assert_eq!(full_total("some avg10=0.00 total=1\n"), None);
    }
}
