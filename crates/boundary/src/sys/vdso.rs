//! vDSO resolution, `/proc/self/auxv` fallback, and direct `CSysImpl` clock/`stat` helpers.

use super::*;

pub(super) const V_CLOCK_GETTIME: usize = 0;
pub(super) const V_CLOCK_GETRES: usize = 1;
pub(super) const V_GETTIMEOFDAY: usize = 2;
pub(super) const V_TIME: usize = 3;
pub(super) const V_GETCPU: usize = 4;
/// In [`crate::startup_names`]: the first heap slow path resolves them.
const VDSO_NAMES: [&[u8]; 5] = {
    use crate::startup_names as n;
    [n::VDSO_CLOCK_GETTIME, n::VDSO_CLOCK_GETRES, n::VDSO_GETTIMEOFDAY, n::VDSO_TIME, n::VDSO_GETCPU]
};

/// The thread pointer (`ARCH_GET_FS`), or 0 when the query fails: the kernel then writes nothing
/// and the word keeps its 0. `runtime::start` reads 0 as "no thread pointer yet" (a static
/// program) either way, so it tests one word instead of the call's result and then the word.
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
// UNSAFE(extern): calls the C/assembly FFI layer.
#[allow(unsafe_code)]
pub(crate) fn thread_pointer_or_zero() -> u64 {
    let mut v = 0u64;
    let _ =
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
        unsafe { niji_sys_arch_prctl(u(niji_kernel::ops::ArchGet::Fs.code()), xm(&mut v)) };
    v
}

/// Record the vDSO base from the process's auxiliary vector (the process entry,
/// `runtime::start`). A process the entry did not start reads `/proc/self/auxv` on first use.
/// Only the kernel's own value may be passed here: it becomes a slice (`conv::kernel_image`).
#[cfg_attr(not(feature = "runtime"), allow(dead_code))]
pub(crate) fn set_sysinfo_ehdr(base: usize) {
    SYSINFO_EHDR.store(base, Ordering::Release);
}

fn sysinfo_ehdr() -> usize {
    let known = SYSINFO_EHDR.load(Ordering::Acquire);
    if known != usize::MAX {
        return known;
    }
    let base = auxv_from_proc(AT_SYSINFO_EHDR).unwrap_or(0) as usize;
    SYSINFO_EHDR.store(base, Ordering::Release);
    base
}

/// One auxiliary-vector value read from `/proc/self/auxv` (hosted processes, and processes
/// started before the entry code records the vector).
pub(crate) fn auxv_from_proc(key: u64) -> Option<u64> {
    // The vector never changes during the process's life: it is read once. Concurrent first
    // readers store the same words, so the race is benign; the length is published last.
    static WORDS: [AtomicU64; 512] = [const { AtomicU64::new(0) }; 512];
    static LEN: AtomicUsize = AtomicUsize::new(0);
    if LEN.load(Ordering::Acquire) == 0 {
        let mut words = [0u64; 512];
        let n = auxv_read_proc(&mut words)?;
        for (a, w) in WORDS.iter().zip(&words).take(n) {
            a.store(*w, Ordering::Relaxed);
        }
        LEN.store(n, Ordering::Release);
    }
    // The (key, value) pairs in place, up to AT_NULL.
    let n = LEN.load(Ordering::Acquire);
    WORDS
        .get(..n)?
        .as_chunks::<2>().0.iter()
        .filter_map(|p| Some((p.first()?.load(Ordering::Relaxed), p.get(1)?.load(Ordering::Relaxed))))
        .take_while(|&(k, _)| k != 0)
        .find(|&(k, _)| k == key)
        .map(|(_, v)| v)
}

/// `/proc/self/auxv` as words into `words`; how many.
fn auxv_read_proc(words: &mut [u64; 512]) -> Option<usize> {
    let sys = CSys;
    let path = niji_kernel::kpath!("/proc/self/auxv");
    let fd = sys.openat(Fd::CWD, path, O_RDONLY | O_CLOEXEC, 0).ok()?;
    let mut bytes = [0u8; 4096];
    let mut len = 0usize;
    while let Some(rest) = bytes.get_mut(len..) {
        match sys.read(fd, rest) {
            Ok(0) | Err(_) => break,
            Ok(n) => len = len.saturating_add(n),
        }
    }
    let _ = sys.close(fd);
    let n = auxv::words_from_bytes(bytes.get(..len)?, words);
    (n != 0).then_some(n)
}

/// Resolve the vDSO functions from the image at `base` (0 = no vDSO: nothing resolves).
pub(super) fn resolve_vdso(base: usize) -> [usize; 5] {
    let mut out = [0usize; 5];
    if base == 0 {
        return out;
    }
    let header = conv::kernel_image(base, niji_kernel::vdso::HEADER_LEN);
    let Some(len) = niji_kernel::vdso::image_len(header) else { return out };
    let Some(image) = niji_kernel::vdso::Vdso::parse(conv::kernel_image(base, len)) else { return out };
    // One walk over the symbols for all five.
    for (slot, off) in out.iter_mut().zip(image.lookup_many(&VDSO_NAMES, crate::startup_names::VDSO_VERSION)) {
        *slot = off.map_or(0, |off| base.wrapping_add(off));
    }
    out
}

/// A vDSO function's address, or `None` when the kernel has none. A resolved slot is read inline
/// (one load per call on the clock paths); the first call and an absent function go through
/// [`vdso_resolve`].
#[inline(always)]
pub(super) fn vdso_fn(which: usize) -> Option<usize> {
    match vdso_ready(which) {
        0 => vdso_resolve(which),
        a => Some(a),
    }
}

/// A vDSO function's address once its slot is resolved, else 0: one relaxed load and no call, for
/// the per-call paths that leave for a cold function when it is 0.
#[inline(always)]
fn vdso_ready(which: usize) -> usize {
    VDSO_FNS.get(which).map_or(0, |a| a.load(Ordering::Relaxed))
}

// Fixed boundary for its start-up/fork hot-text key (off the hot paths: the call is free).
#[inline(never)]
#[cold]
// UNSAFE(extern): publishes the resolved vDSO `time` pointer to the assembly direct entry.
#[allow(unsafe_code)]
fn vdso_resolve(which: usize) -> Option<usize> {
    if VDSO_STATE.load(Ordering::Acquire) == 0 {
        let fns = resolve_vdso(sysinfo_ehdr());
        for (slot, v) in VDSO_FNS.iter().zip(fns) {
            slot.store(v, Ordering::Relaxed);
        }
        let time_fn = fns.get(V_TIME).copied().unwrap_or(0);
        // UNSAFE(extern) SAFETY: `time_fn` is 0 or the kernel vDSO `time(time_t *)` address.
        unsafe { ffi::niji_machine_set_vdso_time(time_fn) };
        VDSO_STATE.store(1, Ordering::Release);
    }
    VDSO_FNS.get(which).map(|a| a.load(Ordering::Relaxed)).filter(|&a| a != 0)
}

impl<const CP: bool> CSysImpl<CP> {
    /// True if the kernel provides a vDSO `clock_gettime` (spec Appendix A.2 vDSO).
    pub fn vdso_clock_gettime_available(&self) -> bool {
        vdso_fn(V_CLOCK_GETTIME).is_some()
    }

    /// `clock_gettime` through the system call, bypassing the vDSO (for tests of the call).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn clock_gettime_syscall(&self, clock: i32) -> KResult<Timespec> {
        let mut ts = Timespec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_gettime(2)`.
            unsafe { niji_sys_clock_gettime(i64::from(clock), m(&mut ts)) }).map(|()| ts)
    }

    /// `time(t)` through the vDSO when its slot is already resolved: one load, a test and a tail
    /// jump, no frame. `Err(t)` gives `t` back when the slot is not resolved yet (or the kernel has no
    /// vDSO `time`), for [`Self::vdso_time`] and the fallback, kept out of line by the caller.
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn vdso_time_ready<'a>(&self, t: Option<&'a mut i64>) -> Result<i64, Option<&'a mut i64>> {
        match vdso_ready(V_TIME) {
            0 => Err(t),
            func => Ok(
                // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                unsafe { ffi::niji_machine_vtail1(om(t), func) }),
        }
    }

    /// `time(t)` straight through the vDSO, which stores into `t` itself and cannot fail; `None`
    /// when the kernel has no vDSO `time`. Resolves the slot on the first call.
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn vdso_time(&self, t: Option<&mut i64>) -> Option<i64> {
        vdso_fn(V_TIME).map(|func|
            // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
            unsafe { ffi::niji_machine_vtail1(om(t), func) })
    }

    /// `gettimeofday(tv, NULL)` through the vDSO when its slot is already resolved; `Err(tv)` gives
    /// `tv` back otherwise (as [`Self::vdso_time_ready`]). The zone is never asked of it (D-23.1).
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(crate) fn vdso_gettimeofday_ready(&self, tv: *mut Timeval) -> Result<KResult<()>, *mut Timeval> {
        match vdso_ready(V_GETTIMEOFDAY) {
            0 => Err(tv),
            func => Ok(unit(
                // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                unsafe { ffi::niji_machine_vtail2(tv.cast(), ptr::null_mut(), func) })),
        }
    }

    /// `gettimeofday(tv, NULL)` straight through the vDSO, which stores into `tv` itself; `None`
    /// when the kernel has no vDSO `gettimeofday`. Resolves the slot on the first call. The zone
    /// is never asked of it (D-23.1).
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(crate) fn vdso_gettimeofday(&self, tv: *mut Timeval) -> Option<KResult<()>> {
        vdso_fn(V_GETTIMEOFDAY).map(|func| unit(
            // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
            unsafe { ffi::niji_machine_vtail2(tv.cast(), ptr::null_mut(), func) }))
    }

    /// `gettimeofday` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn gettimeofday_syscall(&self) -> KResult<(Timeval, Timezone)> {
        let (mut tv, mut tz) = (Timeval::default(), Timezone::default());
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `gettimeofday(2)`.
            unsafe { niji_sys_gettimeofday(m(&mut tv), m(&mut tz)) }).map(|()| (tv, tz))
    }

    /// `time` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn time_syscall(&self) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `time(2)`.
            unsafe { niji_sys_time(ptr::null_mut()) }).map(|v| v as i64)
    }

    /// `getcpu` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn getcpu_syscall(&self) -> KResult<(u32, u32)> {
        let (mut cpu, mut node) = (0u32, 0u32);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getcpu(2)`.
            unsafe { niji_sys_getcpu(m(&mut cpu), m(&mut node), ptr::null_mut()) }).map(|()| (cpu, node))
    }

    /// `clock_getres` through the system call.
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn clock_getres_syscall(&self, clock: i32) -> KResult<Timespec> {
        let mut ts = Timespec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_getres(2)`.
            unsafe { niji_sys_clock_getres(i64::from(clock), m(&mut ts)) }).map(|()| ts)
    }

    /// `fstatat` with the kernel writing the result straight into `dst` (the caller's object):
    /// no zeroed temporary and no two 144-byte copies (which would take ~290 of ~310 user
    /// instructions per call). `dst` is written only on success (the kernel copies the
    /// result out as its last step).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn fstatat_into(&self, dir: Fd, path: KStr<'_>, flags: u32, dst: &mut Stat) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `newfstatat(2)`.
            unsafe { niji_sys_newfstatat(f(dir), s(path), m(dst), u(flags)) })
    }

    /// `fstat` into the caller's object (see [`fstatat_into`](Self::fstatat_into)).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn fstat_into(&self, fd: Fd, dst: &mut Stat) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fstat(2)`.
            unsafe { niji_sys_fstat(f(fd), m(dst)) })
    }

    /// `statx` into the caller's object (see [`fstatat_into`](Self::fstatat_into); 256 bytes).
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub fn statx_into(&self, dir: Fd, path: KStr<'_>, flags: u32, mask: u32, dst: &mut Statx) -> KResult<()> {
        match unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `statx(2)`.
            unsafe { niji_sys_statx(f(dir), s(path), u(flags), u(mask), m(dst)) }) {
            Err(Errno::ENOSYS) => self.statx_from_fstatat(dir, path, flags, dst),
            other => other,
        }
    }

    /// `statx` emulated with `newfstatat` for a kernel (or seccomp policy) that answers the call
    /// with `ENOSYS`: only reached after that answer, so the normal path pays nothing. As the
    /// reference does, `mask` is ignored, only the flags `fstatat` can honour (`AT_SYMLINK_NOFOLLOW`,
    /// `AT_NO_AUTOMOUNT`, `AT_EMPTY_PATH`) are accepted (any other bit is `EINVAL`), and the result
    /// carries exactly the `stat` fields (`stx_mask` = `STATX_BASIC_STATS` minus `STATX_BTIME`
    /// minus `STATX_MNT_ID`, i.e. 0x7ff); the rest stays zero.
    #[cold]
    fn statx_from_fstatat(&self, dir: Fd, path: KStr<'_>, flags: u32, dst: &mut Statx) -> KResult<()> {
        const KEPT: u32 = 0x100 | 0x800 | 0x1000;
        if flags & !KEPT != 0 {
            return Err(Errno::EINVAL);
        }
        let mut st = Stat::default();
        self.fstatat_into(dir, path, flags, &mut st)?;
        *dst = statx_of_stat(&st);
        Ok(())
    }
}

/// The `statx` shape of a `stat` result (the `ENOSYS` emulation); `stx_mask` names exactly the
/// fields filled.
fn statx_of_stat(st: &Stat) -> Statx {
    const STATX_BASIC_NO_BTIME_MNT: u32 = 0x7ff;
    // The kernel's `new_decode_dev`: major in bits 8..20 and 32.., minor in bits 0..8 and 12..
    fn major(d: u64) -> u32 {
        u32::try_from(((d >> 8) & 0xfff) | ((d >> 32) & !0xfff)).unwrap_or(0)
    }
    fn minor(d: u64) -> u32 {
        u32::try_from((d & 0xff) | ((d >> 12) & !0xff)).unwrap_or(0)
    }
    fn ts(t: Timespec) -> StatxTimestamp {
        let mut x = StatxTimestamp::default();
        x.sec = t.sec;
        x.nsec = u32::try_from(t.nsec).unwrap_or(0);
        x
    }
    let mut x = Statx::default();
    x.mask = STATX_BASIC_NO_BTIME_MNT;
    x.blksize = u32::try_from(st.blksize).unwrap_or(0);
    x.nlink = u32::try_from(st.nlink).unwrap_or(u32::MAX);
    x.uid = st.uid;
    x.gid = st.gid;
    x.mode = u16::try_from(st.mode & 0xffff).unwrap_or(0);
    x.ino = st.ino;
    x.size = u64::try_from(st.size).unwrap_or(0);
    x.blocks = u64::try_from(st.blocks).unwrap_or(0);
    x.atime = ts(st.atime);
    x.ctime = ts(st.ctime);
    x.mtime = ts(st.mtime);
    x.rdev_major = major(st.rdev);
    x.rdev_minor = minor(st.rdev);
    x.dev_major = major(st.dev);
    x.dev_minor = minor(st.dev);
    x
}
