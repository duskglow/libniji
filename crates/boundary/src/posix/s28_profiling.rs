//! Translation for spec §28: profiling and instrumentation (PROFILING-GMON).
//!
//! The data model is `niji::prof`. `mcount`/`_mcount`/`__fentry__` are assembly
//! (csys/src/machine/mcount.S) that save the argument registers and call
//! `niji_mcount_record(frompc, selfpc)`. Sampling is `ITIMER_PROF` with a `SIGPROF` handler
//! (SA_SIGINFO | SA_RESTART, every signal blocked, as glibc installs it) that reads the
//! interrupted pc from the ucontext. `monstartup` maps the histogram and the arc table once and
//! never unmaps them, so a late `mcount` never touches freed memory. gmon.out holds link-time
//! pcs: the executable's load bias is subtracted from every pc written (0 for a non-PIE; a PIE's
//! load address), so gprof matches them with the executable's symbols (probe-settled, SL-CRT-2).

use core::sync::atomic::{compiler_fence, fence, AtomicBool, AtomicI32, AtomicU16, AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering::{AcqRel, Acquire, Relaxed, Release, SeqCst}};

use niji::prof::{self, Arcs, Text};
use niji_abi::ctypes::{c_int, c_uint, c_void};
use niji_kernel::errno::{Errno, KResult};
use niji_kernel::fd::Fd;
use niji_kernel::KStr;
use niji_kernel::sys::Sys;
use niji_kernel::uapi::{Itimerval, SigSet, Timeval, MAP_ANONYMOUS, MAP_PRIVATE, O_CLOEXEC, O_CREAT, O_NOFOLLOW, O_TRUNC, O_WRONLY, PROT_READ, PROT_WRITE, SA_RESTART, SA_SIGINFO, SIGPROF};
use niji_legacy::signal_compat::CSigaction;

use crate::export;
use crate::ret;
use crate::sys::CSys;

const ITIMER_PROF: u32 = 2;
/// Offset of `uc_mcontext.gregs[REG_RIP]` in the kernel's x86_64 `ucontext_t`.
const UC_RIP: usize = 168;

/// `struct prof` of `<sys/profil.h>` (sprofil's regions).
#[repr(C)]
pub struct Prof {
    base: usize,
    size: usize,
    off: usize,
    scale: u64,
}

/// Serialises sampling configuration writers (`profil`, `sprofil`, `moncontrol`). Never taken
/// by `on_sigprof`, which reads the seqlock without blocking.
static CONFIG_LOCK: crate::fork::ResetLock = crate::fork::ResetLock::new(crate::fork::USED_PROFIL);
/// Seqlock sequence counter for sampling configuration: even = stable, odd = update in progress.
static SEQ: AtomicUsize = AtomicUsize::new(0);
/// Active sampling mode: off, single `profil` buffer, or `sprofil` region table.
static MODE: AtomicU8 = AtomicU8::new(MODE_OFF);
const MODE_OFF: u8 = 0;
const MODE_SINGLE: u8 = 1;
const MODE_REGIONS: u8 = 2;

/// The sampling state the `SIGPROF` handler reads under [`SEQ`].
static BUF: AtomicUsize = AtomicUsize::new(0);
static NBINS: AtomicUsize = AtomicUsize::new(0);
static OFFSET: AtomicUsize = AtomicUsize::new(0);
static SCALE: AtomicU64 = AtomicU64::new(0);
static REGIONS: AtomicUsize = AtomicUsize::new(0);
static NREGIONS: AtomicUsize = AtomicUsize::new(0);
static WIDE: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static OLD_HANDLER: AtomicUsize = AtomicUsize::new(0);
static OLD_FLAGS: AtomicI32 = AtomicI32::new(0);
static OLD_MASK: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SampleConfig {
    Off,
    Single { buf: usize, nbins: usize, offset: usize, scale: u64 },
    Regions { regions: usize, nregions: usize, wide: bool },
}

/// Reset the profiling writer lock and any mid-update seqlock state in a `fork` child.
pub(crate) fn after_fork_child() {
    CONFIG_LOCK.reset();
    let seq = SEQ.load(Relaxed);
    if seq & 1 != 0 {
        MODE.store(MODE_OFF, Relaxed);
        SEQ.store(seq.wrapping_add(1), Release);
    }
}

/// Publish a complete sampling configuration tear-free under [`CONFIG_LOCK`].
fn publish_config(cfg: SampleConfig) {
    let seq = SEQ.load(Relaxed) & !1;
    SEQ.store(seq.wrapping_add(1), Relaxed);
    fence(Release);
    compiler_fence(SeqCst);
    match cfg {
        SampleConfig::Off => {
            MODE.store(MODE_OFF, Relaxed);
            BUF.store(0, Relaxed);
            NBINS.store(0, Relaxed);
            OFFSET.store(0, Relaxed);
            SCALE.store(0, Relaxed);
            REGIONS.store(0, Relaxed);
            NREGIONS.store(0, Relaxed);
            WIDE.store(false, Relaxed);
        }
        SampleConfig::Single { buf, nbins, offset, scale } => {
            MODE.store(MODE_SINGLE, Relaxed);
            BUF.store(buf, Relaxed);
            NBINS.store(nbins, Relaxed);
            OFFSET.store(offset, Relaxed);
            SCALE.store(scale, Relaxed);
            REGIONS.store(0, Relaxed);
            NREGIONS.store(0, Relaxed);
            WIDE.store(false, Relaxed);
        }
        SampleConfig::Regions { regions, nregions, wide } => {
            MODE.store(MODE_REGIONS, Relaxed);
            BUF.store(0, Relaxed);
            NBINS.store(0, Relaxed);
            OFFSET.store(0, Relaxed);
            SCALE.store(0, Relaxed);
            REGIONS.store(regions, Relaxed);
            NREGIONS.store(nregions, Relaxed);
            WIDE.store(wide, Relaxed);
        }
    }
    compiler_fence(SeqCst);
    SEQ.store(seq.wrapping_add(2), Release);
}

/// Wait-free, async-signal-safe snapshot of the sampling configuration. Returns `None` when
/// sampling is off or an update is in progress (never spins or blocks).
#[inline]
fn load_snapshot() -> Option<SampleConfig> {
    load_snapshot_with(|| ())
}

#[inline]
fn load_snapshot_with(on_mid: impl FnOnce()) -> Option<SampleConfig> {
    let s1 = SEQ.load(Acquire);
    if s1 & 1 != 0 {
        return None;
    }
    compiler_fence(SeqCst);
    let mode = MODE.load(Relaxed);
    let cfg = if mode == MODE_SINGLE {
        SampleConfig::Single {
            buf: BUF.load(Relaxed),
            nbins: NBINS.load(Relaxed),
            offset: OFFSET.load(Relaxed),
            scale: SCALE.load(Relaxed),
        }
    } else if mode == MODE_REGIONS {
        SampleConfig::Regions {
            regions: REGIONS.load(Relaxed),
            nregions: NREGIONS.load(Relaxed),
            wide: WIDE.load(Relaxed),
        }
    } else {
        return None;
    };
    on_mid();
    fence(Acquire);
    compiler_fence(SeqCst);
    if SEQ.load(Relaxed) != s1 {
        return None;
    }
    Some(cfg)
}

/// `monstartup`'s tables: none, mapped and off, mapped and on, failed.
static MON: AtomicU8 = AtomicU8::new(MON_NONE);
const MON_NONE: u8 = 0;
const MON_OFF: u8 = 1;
const MON_ON: u8 = 2;
const MON_FAILED: u8 = 3;
static TEXT: [AtomicUsize; 4] = [const { AtomicUsize::new(0) }; 4];
static HIST: AtomicUsize = AtomicUsize::new(0);
static KEYS: AtomicUsize = AtomicUsize::new(0);
static COUNTS: AtomicUsize = AtomicUsize::new(0);
static SLOTS: AtomicUsize = AtomicUsize::new(0);

fn aligned_nonnull<T>(ptr: *const T) -> bool {
    !ptr.is_null() && ptr.is_aligned()
}

// UNSAFE(slice): bump_at views validated profil counter addresses as atomics.
#[allow(unsafe_code)]
fn bump_at(base: usize, index: usize, wide: bool) -> bool {
    if base == 0 {
        return false;
    }
    let unit = if wide { core::mem::size_of::<AtomicU32>() } else { core::mem::size_of::<AtomicU16>() };
    let Some(offset) = index.checked_mul(unit) else { return false };
    let Some(addr) = base.checked_add(offset) else { return false };
    if addr.checked_add(unit).is_none() {
        return false;
    }
    if wide {
        let ptr = core::ptr::with_exposed_provenance::<AtomicU32>(addr);
        if !aligned_nonnull(ptr) {
            return false;
        }
        // UNSAFE(slice) SAFETY: ptr is non-null, 4-aligned, and inside the caller's sprofil region.
        unsafe { &*ptr }.fetch_add(1, Relaxed);
    } else {
        let ptr = core::ptr::with_exposed_provenance::<AtomicU16>(addr);
        if !aligned_nonnull(ptr) {
            return false;
        }
        // UNSAFE(slice) SAFETY: ptr is non-null, 2-aligned, and inside the caller's profil buffer or region.
        unsafe { &*ptr }.fetch_add(1, Relaxed);
    }
    true
}

// UNSAFE(slice): reads the caller's sprofil region table after validating alignment and bounds.
#[allow(unsafe_code)]
fn sample_regions(pc: usize, regions: usize, nregions: usize, wide: bool) -> bool {
    if regions == 0 || nregions == 0 {
        return false;
    }
    let Some(bytes) = nregions.checked_mul(core::mem::size_of::<Prof>()) else { return false };
    if isize::try_from(bytes).is_err() || regions.checked_add(bytes).is_none() {
        return false;
    }
    let ptr = core::ptr::with_exposed_provenance::<Prof>(regions);
    if !aligned_nonnull(ptr) {
        return false;
    }
    let unit = if wide { 4 } else { 2 };
    // UNSAFE(slice) SAFETY: ptr is non-null, Prof-aligned, bytes <= isize::MAX, and sprofil's
    // caller keeps its nregions entries alive while profiling runs.
    let table = unsafe { core::slice::from_raw_parts(ptr, nregions) };
    for r in table {
        if let Some(i) = prof::profil_bin(pc, r.off, r.scale, r.size.checked_div(unit).unwrap_or(0)) {
            return bump_at(r.base, i, wide);
        }
    }
    false
}

fn sample_pc(pc: usize) -> bool {
    let Some(cfg) = load_snapshot() else { return false };
    match cfg {
        SampleConfig::Off => false,
        SampleConfig::Single { buf, nbins, offset, scale } => {
            prof::profil_bin(pc, offset, scale, nbins).is_some_and(|i| bump_at(buf, i, false))
        }
        SampleConfig::Regions { regions, nregions, wide } => sample_regions(pc, regions, nregions, wide),
    }
}

#[allow(clippy::as_conversions)] // a function pointer's address: the only spelling Rust has
fn handler_addr() -> usize {
    on_sigprof as extern "C" fn(c_int, *mut c_void, *mut c_void) as usize
}

// UNSAFE(slice): the SIGPROF handler reads the interrupted pc from the kernel ucontext.
#[allow(unsafe_code)]
extern "C" fn on_sigprof(_sig: c_int, _info: *mut c_void, ctx: *mut c_void) {
    if ctx.is_null() {
        return;
    }
    // UNSAFE(slice) SAFETY: the kernel passes the interrupted context to an SA_SIGINFO handler.
    let pc = unsafe { ctx.cast::<u8>().wrapping_add(UC_RIP).cast::<usize>().read_unaligned() };
    let _ = sample_pc(pc);
}

fn timer(usec: i64) -> KResult<()> {
    let t = Timeval { sec: 0, usec };
    CSys.setitimer(ITIMER_PROF, &Itimerval { interval: t, value: t }).map(|_| ())
}

fn sigaction(act: &CSigaction, old: Option<&mut CSigaction>) -> KResult<()> {
    let prev = niji_legacy::signal_compat::sigaction(SIGPROF, Some(act), crate::sys::restorer_addr(), crate::raw::sigaction)?;
    if let Some(o) = old {
        *o = prev;
    }
    Ok(())
}

/// Start sampling with the parameters already stored, or stop (`on == false`).
fn sampling(on: bool) -> KResult<()> {
    if !on {
        if RUNNING.swap(false, AcqRel) {
            timer(0)?;
            let mut act = CSigaction::new(OLD_HANDLER.load(Relaxed), SigSet::empty(), 0);
            act.flags = OLD_FLAGS.load(Relaxed);
            act.mask[0] = OLD_MASK.load(Relaxed);
            sigaction(&act, None)?;
        }
        return Ok(());
    }
    if !RUNNING.load(Acquire) {
        let mut act = CSigaction::new(handler_addr(), SigSet::empty(), SA_SIGINFO | SA_RESTART);
        act.mask = [!0; 16];
        let mut old = CSigaction::new(0, SigSet::empty(), 0);
        sigaction(&act, Some(&mut old))?;
        OLD_HANDLER.store(old.handler, Relaxed);
        OLD_FLAGS.store(old.flags, Relaxed);
        OLD_MASK.store(old.mask[0], Relaxed);
        RUNNING.store(true, Release);
    }
    timer(prof::TICK_USEC)
}

fn profil_set(buf: usize, size: usize, offset: usize, scale: u64) -> KResult<c_int> {
    let _g = CONFIG_LOCK.lock(&CSys);
    if buf == 0 {
        publish_config(SampleConfig::Off);
        sampling(false)?;
        return Ok(0);
    }
    publish_config(SampleConfig::Single { buf, nbins: size / 2, offset, scale });
    sampling(true).map(|()| 0)
}

fn sprofil_set(regions: *const Prof, count: c_int, tvp: Option<&mut Timeval>, flags: c_uint) -> KResult<c_int> {
    let _g = CONFIG_LOCK.lock(&CSys);
    let n = usize::try_from(count).unwrap_or(0);
    let r = if regions.is_null() || n == 0 {
        publish_config(SampleConfig::Off);
        sampling(false).map(|()| 0)
    } else {
        publish_config(SampleConfig::Regions {
            regions: regions.addr(),
            nregions: n,
            wide: flags & 1 != 0,
        });
        sampling(true).map(|()| 0)
    };
    if let (Ok(_), Some(tv)) = (&r, tvp) {
        *tv = Timeval { sec: 0, usec: prof::TICK_USEC };
    }
    r
}

export! { "GLIBC_2.2.5";
pub extern "C" fn profil(buf: *mut u16, size: usize, offset: usize, scale: c_uint) -> c_int {
    ret::int32(profil_set(buf.addr(), size, offset, u64::from(scale)))
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn sprofil(regions: *const Prof, count: c_int, tvp: Option<&mut Timeval>, flags: c_uint) -> c_int {
    ret::int32(sprofil_set(regions, count, tvp, flags))
}}

fn text() -> Text {
    Text { low: TEXT[0].load(Relaxed), high: TEXT[1].load(Relaxed), bins: TEXT[2].load(Relaxed), scale: u64::try_from(TEXT[3].load(Relaxed)).unwrap_or(0) }
}

// UNSAFE(slice): arcs views the arc table monstartup mapped, which is never unmapped.
#[allow(unsafe_code)]
fn arcs() -> Arcs<'static> {
    let n = SLOTS.load(Acquire);
    // UNSAFE(slice) SAFETY: monstartup mapped n zeroed key slots and never unmaps them.
    let keys = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicU64>(KEYS.load(Relaxed)), n) };
    // UNSAFE(slice) SAFETY: monstartup mapped n zeroed count slots and never unmaps them.
    let counts = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicU32>(COUNTS.load(Relaxed)), n) };
    Arcs::new(keys, counts)
}

export! { "GLIBC_2.2.5";
pub extern "C" fn monstartup(low: usize, high: usize) {
    if MON.compare_exchange(MON_NONE, MON_FAILED, AcqRel, Acquire).is_err() {
        return;
    }
    let Some(t) = Text::new(low, high) else { return };
    let slots = t.arc_slots();
    let hist = t.bins.saturating_mul(2).next_multiple_of(8);
    let total = hist.saturating_add(slots.saturating_mul(12));
    let Ok(region) = CSys.mmap(0, total, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, None, 0) else { return };
    let base = region.addr();
    for (cell, v) in TEXT.iter().zip([t.low, t.high, t.bins, usize::try_from(t.scale).unwrap_or(0)]) {
        cell.store(v, Relaxed);
    }
    HIST.store(base, Relaxed);
    KEYS.store(base.wrapping_add(hist), Relaxed);
    COUNTS.store(base.wrapping_add(hist).wrapping_add(slots.wrapping_mul(8)), Relaxed);
    SLOTS.store(slots, Release);
    MON.store(MON_OFF, Release);
    moncontrol(1);
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __monstartup(low: usize, high: usize) {
    monstartup(low, high)
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn moncontrol(mode: c_int) {
    let state = MON.load(Acquire);
    if state != MON_OFF && state != MON_ON {
        return;
    }
    if mode != 0 {
        let t = text();
        if profil_set(HIST.load(Relaxed), t.bins.wrapping_mul(2), t.low, t.scale).is_ok() {
            MON.store(MON_ON, Release);
        }
    } else {
        MON.store(MON_OFF, Release);
        let _ = profil_set(0, 0, 0, 0);
    }
}}

export! { local "niji_mcount_record";
/// The body of `mcount`, `_mcount` and `__fentry__` (csys/src/machine/mcount.S): one traversal
/// of the arc from the instrumented function's caller (`from`) to the function (`to`).
pub extern "C" fn mcount_record(from: usize, to: usize) {
    if MON.load(Acquire) == MON_ON {
        arcs().record(&text(), from, to);
    }
}}

/// Every recorded arc as `(from, self, count)`, for the in-process tests of `mcount` and
/// `__fentry__`; nothing before a successful `monstartup`.
pub fn each_arc(f: impl FnMut(usize, usize, u32)) {
    let state = MON.load(Acquire);
    if state == MON_OFF || state == MON_ON {
        arcs().each(&text(), f);
    }
}

/// Test fixture for `mcount` and `__fentry__` (csys/src/machine/mcount.S): the text addresses of
/// an instrumented fentry site, an instrumented mcount site and the caller that calls them.
pub fn probe_sites() -> [usize; 3] {
    let mut out = [0usize; 3];
    crate::ffi::niji_machine_probe_addrs(&mut out);
    out
}

/// Test fixture: call the mcount site (`mcount`) or the fentry site `n` times from the probe caller.
// UNSAFE(extern): invokes the assembly mcount/fentry probe fixture.
#[allow(unsafe_code)]
pub fn probe_run(mcount: bool, n: u32) {
    // UNSAFE(extern) SAFETY: test fixture invokes the crate's own mcount/fentry probe sites.
    unsafe { crate::ffi::niji_machine_probe_run(u32::from(mcount), n) };
}

/// `gmon.out` or `$GMON_OUT_PREFIX.<pid>` (secure_getenv), NUL-terminated, in `buf`: its length.
fn out_name(buf: &mut [u8; 4096]) -> Option<usize> {
    let mut len = 0usize;
    crate::conv::with_scope(|scope| {
        let mut put = |bytes: &[u8]| -> Option<()> {
            let end = len.checked_add(bytes.len()).filter(|&e| e < 4096)?;
            buf.get_mut(len..end)?.copy_from_slice(bytes);
            len = end;
            Some(())
        };
        match crate::process::secure_getenv(b"GMON_OUT_PREFIX").map(|a| crate::strz::env_value(scope, a)) {
            Some(prefix) => {
                let mut digits = [0u8; 20];
                let mut at = digits.len();
                let mut pid = u64::try_from(CSys.getpid()).unwrap_or(0);
                loop {
                    at = at.checked_sub(1)?;
                    *digits.get_mut(at)? = b'0'.wrapping_add(u8::try_from(pid % 10).unwrap_or(0));
                    pid /= 10;
                    if pid == 0 {
                        break;
                    }
                }
                put(prefix)?;
                put(b".")?;
                put(digits.get(at..)?)?;
            }
            None => put(b"gmon.out")?,
        }
        put(b"\0")
    })?;
    Some(len)
}

// UNSAFE(slice): write_out views the histogram monstartup mapped, which is never unmapped.
#[allow(unsafe_code)]
fn write_out() -> KResult<()> {
    let mut path = [0u8; 4096];
    let n = out_name(&mut path).ok_or(Errno::ENAMETOOLONG)?;
    let fd = CSys.openat(Fd::CWD, KStr::from_nul_terminated(path.get(..n).unwrap_or(&[]))?, O_WRONLY | O_CREAT | O_TRUNC | O_NOFOLLOW | O_CLOEXEC, 0o666)?;
    let mut out = Out { fd, buf: [0; 4096], len: 0, err: None };
    let t = text();
    let bias = crate::process::executable_bias();
    out.put(&prof::GMON_HEADER);
    out.put(&prof::hist_record(&t, bias));
    // UNSAFE(slice) SAFETY: monstartup mapped t.bins 16-bit bins at HIST.
    let bins = unsafe { core::slice::from_raw_parts(core::ptr::with_exposed_provenance::<AtomicU16>(HIST.load(Relaxed)), t.bins) };
    for b in bins {
        out.put(&b.load(Relaxed).to_le_bytes());
    }
    arcs().each(&t, |from, to, count| out.put(&prof::arc_record(from, to, count, bias)));
    out.flush();
    let _ = CSys.close(fd);
    out.err.map_or(Ok(()), Err)
}

struct Out {
    fd: Fd,
    buf: [u8; 4096],
    len: usize,
    err: Option<Errno>,
}

impl Out {
    fn put(&mut self, bytes: &[u8]) {
        if self.len.saturating_add(bytes.len()) > self.buf.len() {
            self.flush();
        }
        if let Some(dst) = self.buf.get_mut(self.len..self.len.saturating_add(bytes.len())) {
            dst.copy_from_slice(bytes);
            self.len = self.len.saturating_add(bytes.len());
        }
    }
    fn flush(&mut self) {
        let mut done = 0;
        while done < self.len && self.err.is_none() {
            match CSys.write(self.fd, self.buf.get(done..self.len).unwrap_or(&[])) {
                Ok(0) => self.err = Some(Errno::EIO),
                Ok(k) => done = done.saturating_add(k),
                Err(Errno::EINTR) => {}
                Err(e) => self.err = Some(e),
            }
        }
        self.len = 0;
    }
}

export! { "GLIBC_2.2.5";
pub extern "C" fn _mcleanup() {
    moncontrol(0);
    if MON.compare_exchange(MON_OFF, MON_FAILED, AcqRel, Acquire).is_ok() {
        // Profiling data is best effort at exit: an unwritable file is not reported (D-28.1).
        let _ = write_out();
    }
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __profile_frequency() -> c_int {
    prof::PROFILE_HZ
}}

export! { "GLIBC_2.2.5";
pub extern "C" fn __cyg_profile_func_enter(_this_fn: *mut c_void, _call_site: *mut c_void) {}
}

export! { "GLIBC_2.2.5";
pub extern "C" fn __cyg_profile_func_exit(_this_fn: *mut c_void, _call_site: *mut c_void) {}
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used, clippy::panic, clippy::indexing_slicing, clippy::arithmetic_side_effects)]
mod tests {
    use super::*;

    static TEST_SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn reset_state() {
        let _g = CONFIG_LOCK.lock(&CSys);
        let cur = SEQ.load(Relaxed);
        if cur & 1 != 0 {
            SEQ.store(cur.wrapping_add(1), Release);
        }
        publish_config(SampleConfig::Off);
    }

    /// no spec clause: `bump_at` and `profil` ignore null, misaligned, and overflowing counters without UB.
    #[test]
    fn profil_misaligned_and_null_buffers_are_ignored() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        reset_state();
        assert!(!bump_at(0, 0, false));
        assert!(!bump_at(0, 0, true));
        assert!(!bump_at(usize::MAX - 1, 1, false));
        assert!(!bump_at(usize::MAX - 3, 1, true));

        let mut raw = [0u64; 4];
        let odd = raw.as_mut_ptr().cast::<u8>().wrapping_add(1).addr();
        let mod2 = raw.as_mut_ptr().cast::<u8>().wrapping_add(2).addr();
        assert!(!bump_at(odd, 0, false));
        assert!(!bump_at(odd, 0, true));
        assert!(!bump_at(mod2, 0, true));
        assert!(raw.iter().all(|&b| b == 0));

        {
            let _g = CONFIG_LOCK.lock(&CSys);
            publish_config(SampleConfig::Single { buf: odd, nbins: 4, offset: 0x1000, scale: 0x10000 });
        }
        assert!(!sample_pc(0x1002));
        assert!(raw.iter().all(|&b| b == 0));

        let mut aligned = [0u16; 8];
        {
            let _g = CONFIG_LOCK.lock(&CSys);
            publish_config(SampleConfig::Single {
                buf: aligned.as_mut_ptr().addr(),
                nbins: aligned.len(),
                offset: 0x2000,
                scale: 0x10000,
            });
        }
        assert!(sample_pc(0x2004));
        assert_eq!(aligned[2], 1);
        reset_state();
    }

    /// no spec clause: `sprofil` rejects misaligned region tables/buffers and publishes shrinking tables atomically.
    #[test]
    fn sprofil_misaligned_region_and_shrinking_table() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        reset_state();

        let mut raw_table = [0u64; 8];
        let odd_table = raw_table.as_mut_ptr().cast::<u8>().wrapping_add(1).addr();
        assert!(!sample_regions(0x1000, odd_table, 1, false));
        assert!(!sample_regions(0x1000, raw_table.as_ptr().addr(), usize::MAX, false));

        let mut raw_buf = [0u64; 4];
        let odd_buf = raw_buf.as_mut_ptr().cast::<u8>().wrapping_add(1).addr();
        let mod2_buf = raw_buf.as_mut_ptr().cast::<u8>().wrapping_add(2).addr();
        let bad_regions = [
            Prof { base: odd_buf, size: 16, off: 0x1000, scale: 0x10000 },
            Prof { base: mod2_buf, size: 16, off: 0x2000, scale: 0x10000 },
        ];
        assert!(!sample_regions(0x1000, bad_regions.as_ptr().addr(), bad_regions.len(), false));
        assert!(!sample_regions(0x2000, bad_regions.as_ptr().addr(), bad_regions.len(), true));
        assert!(raw_buf.iter().all(|&b| b == 0));

        let mut b0 = [0u32; 4];
        let mut b1 = [0u32; 4];
        let mut b2 = [0u32; 4];
        let mut b3 = [0u32; 4];
        let big = [
            Prof { base: b0.as_mut_ptr().addr(), size: 16, off: 0x1000, scale: 0x10000 },
            Prof { base: b1.as_mut_ptr().addr(), size: 16, off: 0x2000, scale: 0x10000 },
            Prof { base: b2.as_mut_ptr().addr(), size: 16, off: 0x3000, scale: 0x10000 },
            Prof { base: b3.as_mut_ptr().addr(), size: 16, off: 0x4000, scale: 0x10000 },
        ];
        {
            let _g = CONFIG_LOCK.lock(&CSys);
            publish_config(SampleConfig::Regions { regions: big.as_ptr().addr(), nregions: big.len(), wide: true });
        }
        assert!(sample_pc(0x4000));
        assert_eq!(b3[0], 1);

        let small = [Prof { base: b0.as_mut_ptr().addr(), size: 16, off: 0x1000, scale: 0x10000 }];
        {
            let _g = CONFIG_LOCK.lock(&CSys);
            publish_config(SampleConfig::Regions { regions: small.as_ptr().addr(), nregions: small.len(), wide: true });
        }
        assert_eq!(
            load_snapshot(),
            Some(SampleConfig::Regions { regions: small.as_ptr().addr(), nregions: 1, wide: true })
        );
        assert!(!sample_pc(0x4000));
        assert_eq!(b3[0], 1);
        assert!(sample_pc(0x1002));
        assert_eq!(b0[1], 1);
        reset_state();
    }

    /// no spec clause: `on_sigprof` / `load_snapshot` skips mid-update snapshots without blocking and never sees torn configs.
    #[test]
    fn seqlock_skips_mid_update_and_prevents_tearing() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        reset_state();

        let mut bins = [0u16; 8];
        {
            let _g = CONFIG_LOCK.lock(&CSys);
            publish_config(SampleConfig::Single {
                buf: bins.as_mut_ptr().addr(),
                nbins: bins.len(),
                offset: 0x3000,
                scale: 0x10000,
            });
        }

        let even = SEQ.load(Relaxed);
        assert_eq!(even & 1, 0);
        SEQ.store(even.wrapping_add(1), Release);
        assert_eq!(load_snapshot(), None);
        let mut fake_ctx = [0u8; 256];
        let pc: usize = 0x3006;
        fake_ctx[UC_RIP..UC_RIP + core::mem::size_of::<usize>()].copy_from_slice(&pc.to_ne_bytes());
        on_sigprof(SIGPROF, core::ptr::null_mut(), fake_ctx.as_mut_ptr().cast());
        assert_eq!(bins[3], 0, "mid-update sample must be dropped");

        SEQ.store(even.wrapping_add(2), Release);
        assert_eq!(load_snapshot_with(|| { SEQ.fetch_add(2, Release); }), None);

        on_sigprof(SIGPROF, core::ptr::null_mut(), fake_ctx.as_mut_ptr().cast());
        assert_eq!(bins[3], 1);

        let cfg_a = SampleConfig::Single { buf: 0x10000, nbins: 16, offset: 0x1000, scale: 0x10000 };
        let cfg_b = SampleConfig::Single { buf: 0x20000, nbins: 64, offset: 0x9000, scale: 0x08000 };
        let cfg_c = SampleConfig::Regions { regions: 0x30000, nregions: 4, wide: true };
        let cfg_d = SampleConfig::Regions { regions: 0x40000, nregions: 1, wide: false };
        let valid = [cfg_a, cfg_b, cfg_c, cfg_d];
        {
            let _g = CONFIG_LOCK.lock(&CSys);
            publish_config(valid[0]);
        }

        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let stop_w = stop.clone();
        let writer = std::thread::spawn(move || {
            let mut k = 0usize;
            while !stop_w.load(Relaxed) {
                let _g = CONFIG_LOCK.lock(&CSys);
                publish_config(valid[k & 3]);
                k = k.wrapping_add(1);
            }
        });

        let mut seen = 0usize;
        for _ in 0..50_000 {
            if let Some(snap) = load_snapshot() {
                assert!(valid.contains(&snap), "torn snapshot observed: {snap:?}");
                seen += 1;
            }
        }
        stop.store(true, Relaxed);
        writer.join().expect("writer");
        assert!(seen > 0);
        reset_state();
    }

    /// no spec clause: `after_fork_child` resets an interrupted writer lock and odd seqlock sequence.
    #[test]
    fn after_fork_child_clears_interrupted_update_and_lock() {
        let _serial = TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        reset_state();
        CONFIG_LOCK.lock_raw(&CSys, niji_rt::futex::Scope::Private);
        let cur = SEQ.load(Relaxed) & !1;
        SEQ.store(cur.wrapping_add(1), Release);
        after_fork_child();
        assert_eq!(SEQ.load(Acquire) & 1, 0);
        assert_eq!(load_snapshot(), None);
        let _g = CONFIG_LOCK.lock(&CSys);
        drop(_g);
        reset_state();
    }
}
