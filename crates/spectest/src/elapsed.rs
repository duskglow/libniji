//! Elapsed-time bounds for tests (TEST-TIME-BOUNDS, D-X.236), and the CPU-wait reading they share with the plants
//! clock (`xtask/src/plants/clock.rs`, D-X.232).
//!
//! A test that bounds elapsed time asserts one of two different things, and each has its own form here:
//! - **Not too early** (a timeout must not fire, a sleep must not end, before its time): semantics, read on the wall
//!   clock. [`assert_not_before`], or [`Took::assert_not_before`].
//! - **Not too late** (the operation finished within its allowance): [`Took::assert_within`] counts the wall time
//!   minus the time the followed threads waited for a CPU. A host so busy that the operation queued for a CPU does
//!   not fail it; a hang still does, as a thread that hangs (sleeping, or blocked) is not waiting for a CPU, and one
//!   that spins is counted for the time it ran.
//!
//! A [`Span`] follows the calling thread only: the helper is for an operation that thread performs. With one thread
//! the run delay is exact (a thread never runs and waits at once). Summing several threads' waits is not right yet:
//! the cap below credits a wait only while no followed thread runs (the plants clock charges a multi-threaded run its
//! CPU share instead, D-X.238). Not the whole process either: a test binary runs other tests in the same process, and
//! counting their waits would let a hang pass on a busy host.
//!
//! The wait is the thread's `schedstat` run delay (time runnable on a run queue, not running), summed and
//! capped at the wall time the threads did not run ([`Waits::sample`]). Where `schedstat` cannot be read the wait is
//! zero: the bound is then the wall-clock one, never a looser one.
//!
//! A test must not compare a raw `Instant` difference with a bound: `cargo xtask static` (check `time-bounds`) fails
//! on one, outside its allow-list of sites that must bound raw wall time, each with its reason.

extern crate std;

use std::collections::HashMap;
use std::format;
use std::fs;
use std::io;
use std::path::Path;
use std::string::String;
use std::time::{Duration, Instant};
use std::vec::Vec;

/// Run and run-delay nanoseconds per thread id.
pub type Tasks = HashMap<u32, (u64, u64)>;

/// The run and run-delay nanoseconds of one `schedstat` text (`<run ns> <run delay ns> <slices>`).
pub fn schedstat(text: &str) -> (u64, u64) {
    let mut f = text.split_whitespace().map(|x| x.parse::<u64>().unwrap_or(0));
    (f.next().unwrap_or(0), f.next().unwrap_or(0))
}

/// The "full" `total=` of a `cpu.pressure` text, microseconds.
pub fn full_total(text: &str) -> Option<u64> {
    text.lines().find(|l| l.starts_with("full "))?.split_whitespace().find_map(|f| f.strip_prefix("total="))?.parse().ok()
}

/// A set of threads' waits for a CPU, from one sample to the next.
#[derive(Debug, Default)]
pub struct Waits {
    /// Per thread: run and run-delay nanoseconds at the previous sample.
    tasks: Tasks,
}

impl Waits {
    /// The threads' wait for a CPU since the previous sample, given their counters `now` and the wall time `wall`
    /// since that sample: the sum of their run-delay growth, capped at the wall time the threads did not run (two
    /// threads queued for one CPU at the same time wait once, not twice). A thread first seen now counts from zero.
    pub fn sample(&mut self, now: Tasks, wall: Duration) -> Duration {
        let (mut ran, mut waited) = (0u64, 0u64);
        for (tid, (r, w)) in &now {
            let (r0, w0) = self.tasks.get(tid).copied().unwrap_or((0, 0));
            ran = ran.saturating_add(r.saturating_sub(r0));
            waited = waited.saturating_add(w.saturating_sub(w0));
        }
        self.tasks = now;
        Duration::from_nanos(waited).min(wall.saturating_sub(Duration::from_nanos(ran)))
    }
}

/// A process of a process group, as `proc` shows it ([`group_members`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    /// Its process id.
    pub pid: u32,
    /// Its `stat` state letter (`R`, `S`, `D`, `Z`, ...).
    pub state: char,
    /// Whether any of its threads has not exited. A zombie whose threads have all exited holds no CPU, memory or file;
    /// a leader that exited before its other threads shows `Z` while they run.
    pub live: bool,
}

/// Whether a task in `stat` state `state` has exited.
fn exited(state: char) -> bool {
    matches!(state, 'Z' | 'X')
}

/// The state letter and process group of a `stat` line: the fields after the command name, which ends at the last ')'.
fn stat_fields(text: &str) -> Option<(char, u32)> {
    let mut f = text.rsplit_once(')')?.1.split_whitespace();
    let state = f.next()?.chars().next()?;
    Some((state, f.nth(1)?.parse().ok()?))
}

/// Read a `proc` file of a task; `None` when the task has ended (gone, or reaped between listing and reading).
fn read_task_file(path: &Path) -> io::Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(ESRCH) => Ok(None),
        Err(e) => Err(io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
    }
}

/// `ESRCH`: what reading a `proc` file of a task that ended after it was opened gives.
const ESRCH: i32 = 3;

/// The processes of process group `pgid` (with zombies), from `proc` (`/proc` but in tests). An error when `proc`, or
/// a process's `stat`, cannot be read for any reason but the process having ended: an unread group is never empty.
pub fn group_members(proc: &Path, pgid: u32) -> io::Result<Vec<Member>> {
    let mut out = Vec::new();
    for p in fs::read_dir(proc).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", proc.display())))? {
        let p = p?;
        let Some(pid) = p.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Some(stat) = read_task_file(&p.path().join("stat"))? else { continue };
        let Some((state, pgrp)) = stat_fields(&stat) else { continue };
        if pgrp != pgid {
            continue;
        }
        let live = !exited(state) || zombie_has_live_thread(&p.path().join("task"))?;
        out.push(Member { pid, state, live });
    }
    Ok(out)
}

/// Whether any thread listed in a zombie's `task` directory has not exited (none when the directory is gone).
fn zombie_has_live_thread(tasks: &Path) -> io::Result<bool> {
    let list = match fs::read_dir(tasks) {
        Ok(l) => l,
        Err(e) if e.kind() == io::ErrorKind::NotFound || e.raw_os_error() == Some(ESRCH) => return Ok(false),
        Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", tasks.display()))),
    };
    for t in list {
        if read_task_file(&t?.path().join("stat"))?.as_deref().and_then(stat_fields).is_some_and(|(s, _)| !exited(s)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Run and run-delay nanoseconds of every thread of every process in process group `pgid`, and how many CPUs those
/// processes may use between them (at least one). A group that cannot be read has no threads (no waits counted).
pub fn group_tasks(pgid: u32) -> (Tasks, u32) {
    let mut out = Tasks::new();
    let mut mask: Vec<u32> = Vec::new();
    for pid in group_members(Path::new("/proc"), pgid).unwrap_or_default().into_iter().map(|m| m.pid) {
        if let Some(hex) = fs::read_to_string(format!("/proc/{pid}/status")).ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("Cpus_allowed:")).map(String::from)) {
            // Comma-separated 32-bit hex words, the highest CPUs first.
            for (i, w) in hex.trim().rsplit(',').enumerate() {
                let bits = u32::from_str_radix(w, 16).unwrap_or(0);
                // Words come in order, so a word not yet in `mask` is its next one.
                match mask.get_mut(i) {
                    Some(m) => *m |= bits,
                    None => mask.push(bits),
                }
            }
        }
        let Ok(tasks) = fs::read_dir(format!("/proc/{pid}/task")) else { continue };
        for t in tasks.flatten() {
            let Some(tid) = t.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
            if let Ok(s) = fs::read_to_string(t.path().join("schedstat")) {
                out.insert(tid, schedstat(&s));
            }
        }
    }
    (out, mask.iter().map(|w| w.count_ones()).sum::<u32>().max(1))
}

/// The calling thread's id (from `/proc/thread-self`); `None` where it cannot be read.
pub fn this_thread() -> Option<u32> {
    let link = fs::read_link("/proc/thread-self").ok()?;
    link.file_name()?.to_str()?.parse().ok()
}

/// Run and run-delay nanoseconds of the threads `tids` of this process (a thread that has ended is left out).
fn own_tasks(tids: &[u32]) -> Tasks {
    tids.iter().filter_map(|t| Some((*t, schedstat(&fs::read_to_string(format!("/proc/self/task/{t}/schedstat")).ok()?)))).collect()
}

/// An operation being timed: started by [`Span::start`], ended by [`Span::end`].
#[derive(Debug)]
pub struct Span {
    start: Instant,
    tids: Vec<u32>,
    waits: Waits,
}

impl Span {
    /// Start timing an operation of the calling thread.
    pub fn start() -> Span {
        let tids: Vec<u32> = this_thread().into_iter().collect();
        let mut waits = Waits::default();
        waits.sample(own_tasks(&tids), Duration::ZERO);
        Span { start: Instant::now(), tids, waits }
    }

    /// The wall time since the start and the followed threads' wait for a CPU in it (a poll loop's hang guard reads
    /// it on every round).
    pub fn took(&self) -> Took {
        let wall = self.start.elapsed();
        let waited = Waits { tasks: self.waits.tasks.clone() }.sample(own_tasks(&self.tids), wall);
        Took { wall, waited }
    }

    /// End the timing: [`Span::took`].
    pub fn end(self) -> Took {
        self.took()
    }
}

/// A timed operation's wall time and the part of it its threads waited for a CPU.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Took {
    /// Wall time.
    pub wall: Duration,
    /// The part of `wall` the followed threads waited for a CPU (at most `wall`).
    pub waited: Duration,
}

impl Took {
    /// The time the operation could run: wall time minus its wait for a CPU.
    pub fn counted(&self) -> Duration {
        self.wall.saturating_sub(self.waited)
    }

    fn says(&self) -> String {
        format!(
            "{:.3} s counting only the time it could run ({:.3} s wall, {:.3} s waiting for a CPU)",
            self.counted().as_secs_f64(),
            self.wall.as_secs_f64(),
            self.waited.as_secs_f64()
        )
    }

    /// Not too late: the time the operation could run is at most `max`.
    #[track_caller]
    pub fn assert_within(&self, what: &str, max: Duration) {
        assert!(self.counted() <= max, "{what}: took {}, over its bound {:.3} s", self.says(), max.as_secs_f64());
    }

    /// Not too early: at least `min` of wall time passed.
    #[track_caller]
    pub fn assert_not_before(&self, what: &str, min: Duration) {
        assert!(self.wall >= min, "{what}: ended after {:.3} s of wall time, before its {:.3} s", self.wall.as_secs_f64(), min.as_secs_f64());
    }

    /// Both: at least `min` of wall time, and at most `max` of time it could run.
    #[track_caller]
    pub fn assert_between(&self, what: &str, min: Duration, max: Duration) {
        self.assert_not_before(what, min);
        self.assert_within(what, max);
    }
}

/// Not too early: at least `min` of wall time passed since `since`.
#[track_caller]
pub fn assert_not_before(what: &str, since: Instant, min: Duration) {
    Took { wall: since.elapsed(), waited: Duration::ZERO }.assert_not_before(what, min);
}

#[cfg(test)]
mod tests {
    // no spec clause (test tooling): the two forms of an elapsed-time bound.
    use super::*;
    use std::process::Command;
    use std::string::ToString;

    #[test]
    fn waits_are_capped_at_the_time_the_threads_did_not_run() {
        let mut w = Waits::default();
        let ms = |n: u64| n * 1_000_000;
        w.sample(Tasks::from([(1, (0, 0)), (2, (0, 0))]), Duration::ZERO);
        // Two threads each queued 600 ms of one second in which they ran 300 ms between them: 700 ms of the
        // second neither ran, so at most 700 ms are waits.
        let d = w.sample(Tasks::from([(1, (ms(100), ms(600))), (2, (ms(200), ms(600)))]), Duration::from_secs(1));
        assert_eq!(d, Duration::from_millis(700));
        // One thread that waited 50 ms; a new thread counts from zero.
        let d = w.sample(Tasks::from([(1, (ms(100), ms(650))), (3, (0, ms(20)))]), Duration::from_secs(1));
        assert_eq!(d, Duration::from_millis(70));
    }

    // no spec clause (test tooling): the group walk shared by the plants clock and its cleanup reads every member
    // with its liveness (a leader that exited before its threads is live), and fails rather than read an unreadable
    // group as empty.
    #[test]
    fn a_group_is_read_with_each_members_liveness_and_an_unread_one_is_an_error() {
        let root = std::env::temp_dir().join(format!("spectest-group-members-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let made = fake_proc(&root);
        assert!(made.is_ok(), "{made:?}");
        let mut got = group_members(&root, 100).unwrap_or_default();
        got.sort_by_key(|m| m.pid);
        let want = [
            Member { pid: 100, state: 'S', live: true },
            Member { pid: 101, state: 'Z', live: false },
            Member { pid: 102, state: 'Z', live: true },
        ];
        assert_eq!(got, want);
        // A stat that cannot be read though the process is there is an error, not a process to skip.
        let made = fs::create_dir_all(root.join("106/stat"));
        assert!(made.is_ok() && group_members(&root, 100).is_err(), "an unreadable stat read as ended: {made:?}");
        let _ = fs::remove_dir_all(&root);
        // A proc that cannot be listed is an error, never an empty group.
        let e = group_members(&root, 100).err().map(|e| e.to_string());
        assert!(e.as_ref().is_some_and(|e| e.contains(&root.display().to_string())), "an unlistable proc: {e:?}");
        // This process, in the real `/proc`, is a live member of its own group.
        let own = fs::read_to_string("/proc/self/stat").ok().and_then(|s| stat_fields(&s)).map_or(0, |(_, g)| g);
        let all = group_members(Path::new("/proc"), own);
        let me = all.as_ref().ok().and_then(|a| a.iter().find(|m| m.pid == std::process::id()));
        assert!(me.is_some_and(|m| m.live), "group {own}: {all:?}");
    }

    /// Under `root`: group 100 holds a live process whose name has ") " in it, a zombie, and a zombie leader with a
    /// live thread; 104 is of another group, 105 ended before its stat was read, and `meminfo` is not a process.
    fn fake_proc(root: &Path) -> io::Result<()> {
        let task = |pid: u32, tid: u32, line: &str| -> io::Result<()> {
            let d = root.join(format!("{pid}/task/{tid}"));
            fs::create_dir_all(&d)?;
            fs::write(d.join("stat"), line)?;
            if pid == tid {
                fs::write(root.join(format!("{pid}/stat")), line)?;
            }
            Ok(())
        };
        task(100, 100, "100 (a) b) S) S 1 100 100 0")?;
        task(101, 101, "101 (sleep) Z 100 100 100 0")?;
        task(102, 102, "102 (lead) Z 1 100 100 0")?;
        task(102, 103, "103 (lead) S 1 100 100 0")?;
        task(104, 104, "104 (other) R 1 200 200 0")?;
        fs::create_dir_all(root.join("105"))?;
        fs::write(root.join("meminfo"), "")
    }

    #[test]
    fn the_forms_judge_wall_and_counted_time_apart() {
        let t = Took { wall: Duration::from_secs(3), waited: Duration::from_secs(2) };
        assert_eq!(t.counted(), Duration::from_secs(1));
        t.assert_between("x", Duration::from_secs(3), Duration::from_secs(1));
        let late = std::panic::catch_unwind(|| t.assert_within("slow op", Duration::from_millis(999))).err();
        let msg = late.as_ref().and_then(|e| e.downcast_ref::<String>()).cloned().unwrap_or_default();
        assert!(msg.contains("slow op") && msg.contains("1.000 s counting") && msg.contains("3.000 s wall") && msg.contains("2.000 s waiting"), "{msg}");
        assert!(std::panic::catch_unwind(|| t.assert_not_before("early", Duration::from_millis(3001))).is_err(), "wall time, not counted time");
    }

    #[test]
    fn a_sleep_is_counted_in_full() {
        let s = Span::start();
        std::thread::sleep(Duration::from_millis(200));
        let t = s.end();
        assert!(t.wall >= Duration::from_millis(200), "{t:?}");
        assert!(t.counted() >= Duration::from_millis(190), "a sleeping thread does not wait for a CPU: {t:?}");
    }

    #[test]
    fn this_thread_is_a_thread_of_this_process() {
        let Some(t) = this_thread() else {
            std::println!("SKIP: /proc/thread-self cannot be read here");
            return;
        };
        let other = std::thread::spawn(this_thread).join().ok().flatten();
        assert!(other.is_some() && other != Some(t), "{other:?} {t}");
        assert!(fs::metadata(format!("/proc/self/task/{t}/schedstat")).is_ok());
    }

    /// The first CPU this process may use.
    fn first_cpu() -> Option<String> {
        let status = fs::read_to_string("/proc/self/status").ok()?;
        let list = status.lines().find_map(|l| l.strip_prefix("Cpus_allowed_list:"))?.trim().to_string();
        list.split([',', '-']).next().map(String::from)
    }

    #[test]
    fn a_thread_queued_behind_load_has_its_wait_counted_out() {
        // A thread pinned to one CPU with 7 spinners there spins for 200 ms of its own CPU time: about 1.6 s of wall
        // time, nearly all of the rest waiting for the CPU.
        let Some(cpu) = first_cpu() else { return };
        let mut hogs = Vec::new();
        for _ in 0..7 {
            match Command::new("taskset").args(["-c", &cpu, "sh", "-c", "while :; do :; done"]).spawn() {
                Ok(c) => hogs.push(c),
                Err(e) => {
                    std::println!("SKIP: no taskset(1) to load one CPU: {e}");
                    return;
                }
            }
        }
        let me = this_thread().unwrap_or(0);
        let pin = Command::new("taskset").args(["-p", "-c", &cpu, &format!("{me}")]).output();
        let ran = || own_tasks(&[me]).get(&me).map_or(0, |v| v.0);
        let s = Span::start();
        let (t0, r0) = (Instant::now(), ran());
        while ran().saturating_sub(r0) < 200_000_000 && t0.elapsed() < Duration::from_secs(60) {}
        let t = s.end();
        for h in &mut hogs {
            let _ = h.kill();
            let _ = h.wait();
        }
        assert!(pin.is_ok_and(|o| o.status.success()), "the thread was not pinned");
        assert!(t.wall >= Duration::from_millis(800), "the load did not slow the thread: {t:?}");
        assert!(t.counted() < Duration::from_millis(600), "the wait was not counted out: {t:?}");
    }
}
