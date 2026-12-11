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

/// Run and run-delay nanoseconds of every thread of every process in process group `pgid`, and how many CPUs those
/// processes may use between them (at least one).
pub fn group_tasks(pgid: u32) -> (Tasks, u32) {
    let mut out = Tasks::new();
    let mut mask: Vec<u32> = Vec::new();
    let Ok(procs) = fs::read_dir("/proc") else { return (out, 1) };
    for p in procs.flatten() {
        let Some(pid) = p.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else { continue };
        // Fields after the command name, which ends at the last ')': state, ppid, pgrp.
        let pgrp = stat.rsplit_once(')').and_then(|(_, rest)| rest.split_whitespace().nth(2)?.parse::<u32>().ok());
        if pgrp != Some(pgid) {
            continue;
        }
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
