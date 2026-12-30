//! `Sys` implementation helpers for scheduling, resources, IPC, and system/process controls.

use super::vdso::{V_GETCPU, vdso_fn};
use super::*;

impl<const CP: bool> CSysImpl<CP> {
    // ------------------------------------------------------------ scheduling, resources
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_setscheduler(&self, pid: i32, policy: u32, param: &SchedParam) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setscheduler(2)`.
            unsafe { niji_sys_sched_setscheduler(i64::from(pid), u(policy), c(param)) })
    }
    #[inline(always)]
    pub(super) fn sys_sched_getscheduler(&self, pid: i32) -> KResult<u32> {
        r(niji_sys_sched_getscheduler(i64::from(pid))).map(|v| v as u32)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_setparam(&self, pid: i32, param: &SchedParam) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setparam(2)`.
            unsafe { niji_sys_sched_setparam(i64::from(pid), c(param)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_getparam(&self, pid: i32) -> KResult<SchedParam> {
        let mut p = SchedParam::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_getparam(2)`.
            unsafe { niji_sys_sched_getparam(i64::from(pid), m(&mut p)) }).map(|()| p)
    }
    #[inline(always)]
    pub(super) fn sys_sched_get_priority_min(&self, policy: u32) -> KResult<i32> {
        int(niji_sys_sched_get_priority_min(u(policy)))
    }
    #[inline(always)]
    pub(super) fn sys_sched_get_priority_max(&self, policy: u32) -> KResult<i32> {
        int(niji_sys_sched_get_priority_max(u(policy)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_rr_get_interval(&self, pid: i32) -> KResult<Timespec> {
        let mut ts = Timespec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_rr_get_interval(2)`.
            unsafe { niji_sys_sched_rr_get_interval(i64::from(pid), m(&mut ts)) }).map(|()| ts)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_setaffinity(&self, pid: i32, mask: &[u8]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setaffinity(2)`.
            unsafe { niji_sys_sched_setaffinity(i64::from(pid), z(mask.len()), b(mask)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_getaffinity(&self, pid: i32, mask: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_getaffinity(2)`.
            unsafe { niji_sys_sched_getaffinity(i64::from(pid), z(mask.len()), bm(mask)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getcpu(&self) -> KResult<(u32, u32)> {
        match vdso_fn(V_GETCPU) {
            Some(func) => {
                let (mut cpu, mut node) = (0u32, 0u32);
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall3(func, m(&mut cpu), m(&mut node), ptr::null_mut()) }).map(|()| (cpu, node))
            }
            None => self.getcpu_syscall(),
        }
    }
    #[inline(always)]
    pub(super) fn sys_getpriority(&self, which: u32, who: u32) -> KResult<i32> {
        int(niji_sys_getpriority(u(which), u(who)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setpriority(&self, which: u32, who: u32, prio: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setpriority(2)`.
            unsafe { niji_sys_setpriority(u(which), u(who), i64::from(prio)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_prlimit(&self, pid: i32, resource: u32, new: Option<&Rlimit>) -> KResult<Rlimit> {
        let mut old = Rlimit::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prlimit64(2)`.
            unsafe { niji_sys_prlimit64(i64::from(pid), u(resource), oc(new), m(&mut old)) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getrusage(&self, who: i32) -> KResult<Rusage> {
        let mut ru = Rusage::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getrusage(2)`.
            unsafe { niji_sys_getrusage(i64::from(who), m(&mut ru)) }).map(|()| ru)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sysinfo(&self) -> KResult<Sysinfo> {
        let mut si = Sysinfo::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sysinfo(2)`.
            unsafe { niji_sys_sysinfo(m(&mut si)) }).map(|()| si)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_setattr(&self, pid: i32, attr: &SchedAttr, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_setattr(2)`.
            unsafe { niji_sys_sched_setattr(i64::from(pid), c(attr), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sched_getattr(&self, pid: i32, flags: u32) -> KResult<SchedAttr> {
        let mut a = SchedAttr::default();
        let size = a.size();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sched_getattr(2)`.
            unsafe { niji_sys_sched_getattr(i64::from(pid), m(&mut a), u(size), u(flags)) }).map(|()| a)
    }

    // ------------------------------------------------------------ IPC
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_msgget(&self, key: i32, flags: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgget(2)`.
            unsafe { niji_sys_msgget(i64::from(key), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_msgsnd(&self, id: i32, msg: &[u8], flags: u32) -> KResult<()> {
        let text = msg.len().checked_sub(8).ok_or(Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgsnd(2)`.
            unsafe { niji_sys_msgsnd(i64::from(id), b(msg), z(text), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_msgrcv(&self, id: i32, buf: &mut [u8], mtype: i64, flags: u32) -> KResult<usize> {
        let text = buf.len().checked_sub(8).ok_or(Errno::EINVAL)?;
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgrcv(2)`.
            unsafe { niji_sys_msgrcv(i64::from(id), bm(buf), z(text), mtype, u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_msgctl(&self, id: i32, cmd: MsgCtl, buf: &mut MsqidDs) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msgctl(2)`.
            unsafe { niji_sys_msgctl(i64::from(id), u(cmd.code()), m(buf)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_semget(&self, key: i32, nsems: i32, flags: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semget(2)`.
            unsafe { niji_sys_semget(i64::from(key), i64::from(nsems), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_semtimedop(&self, id: i32, ops: &[Sembuf], timeout: Option<&Timespec>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semtimedop(2)`.
            unsafe { niji_sys_semtimedop(i64::from(id), ops.as_ptr().cast(), z(ops.len()), oc(timeout)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_semctl_int(&self, id: i32, num: i32, cmd: SemCtlInt, value: i32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), i64::from(num), u(cmd.code()), i64::from(value)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_semctl_ds(&self, id: i32, cmd: SemCtlDs, buf: &mut SemidDs) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), 0, u(cmd.code()), xm(buf)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_semctl_getall(&self, id: i32, values: &mut [u16]) -> KResult<()> {
        let mut ds = SemidDs::default();
        self.semctl_ds(id, SemCtlDs::Stat, &mut ds)?;
        if (values.len() as u64) < ds.nsems() {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), 0, u(GETALL), values.as_mut_ptr().expose_provenance() as i64) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_semctl_setall(&self, id: i32, values: &[u16]) -> KResult<()> {
        let mut ds = SemidDs::default();
        self.semctl_ds(id, SemCtlDs::Stat, &mut ds)?;
        if (values.len() as u64) < ds.nsems() {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `semctl(2)`.
            unsafe { niji_sys_semctl(i64::from(id), 0, u(SETALL), values.as_ptr().expose_provenance() as i64) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_shmget(&self, key: i32, size_: usize, flags: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmget(2)`.
            unsafe { niji_sys_shmget(i64::from(key), z(size_), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_shmat(&self, id: i32, flags: u32) -> KResult<Region> {
        if flags & SHM_REMAP != 0 {
            return Err(Errno::EINVAL);
        }
        let mut ds = ShmidDs::default();
        self.shmctl(id, ShmCtl::Stat, &mut ds)?;
        let len = page_round(ds.segsz() as usize)?;
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmat(2)`.
            unsafe { niji_sys_shmat(i64::from(id), 0, u(flags)) })? as usize;
        let mut prot = if flags & SHM_RDONLY != 0 { PROT_READ } else { PROT_READ | PROT_WRITE };
        if flags & SHM_EXEC != 0 {
            prot |= PROT_EXEC;
        }
        Ok(Region::__from_kernel(addr, len, prot, RegionKind::Shm))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_shmdt(&self, region: Region) -> KResult<()> {
        if region.kind() != RegionKind::Shm {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmdt(2)`.
            unsafe { niji_sys_shmdt(z(region.addr())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_shmctl(&self, id: i32, cmd: ShmCtl, buf: &mut ShmidDs) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shmctl(2)`.
            unsafe { niji_sys_shmctl(i64::from(id), u(cmd.code()), m(buf)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mq_open(&self, name: KStr<'_>, flags: u32, mode: u32, attr: Option<&MqAttr>) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_open(2)`.
            unsafe { niji_sys_mq_open(s(name), u(flags), u(mode), oc(attr)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mq_unlink(&self, name: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_unlink(2)`.
            unsafe { niji_sys_mq_unlink(s(name)) })
    }
    #[inline(always)]
    pub(super) fn sys_mq_timedsend(&self, fd: Fd, msg: &[u8], prio: u32, timeout: Option<&Timespec>) -> KResult<()> {
        // A cancellation point in the `CP` kernel (§25.3).
        unit(sc!(nr::MQ_TIMEDSEND; f(fd), b(msg), z(msg.len()), u(prio), oc(timeout)))
    }
    #[inline(always)]
    pub(super) fn sys_mq_timedreceive(
        &self,
        fd: Fd,
        buf: &mut [u8],
        prio: Option<&mut u32>,
        timeout: Option<&Timespec>,
    ) -> KResult<usize> {
        size(sc!(nr::MQ_TIMEDRECEIVE; f(fd), bm(buf), z(buf.len()), om(prio), oc(timeout)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mq_notify(&self, fd: Fd, event: Option<&SigEvent>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_notify(2)`.
            unsafe { niji_sys_mq_notify(f(fd), oc(event)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mq_getsetattr(&self, fd: Fd, new: Option<&MqAttr>) -> KResult<MqAttr> {
        let mut old = MqAttr::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mq_getsetattr(2)`.
            unsafe { niji_sys_mq_getsetattr(f(fd), oc(new), m(&mut old)) }).map(|()| old)
    }

    // ------------------------------------------------------------ randomness
    #[inline(always)]
    pub(super) fn sys_getrandom(&self, buf: &mut [u8], flags: u32) -> KResult<usize> {
        size(sc!(nr::GETRANDOM; bm(buf), z(buf.len()), u(flags)))
    }

    // ------------------------------------------------------------ system
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_uname(&self) -> KResult<Utsname> {
        let mut un = Utsname::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `uname(2)`.
            unsafe { niji_sys_uname(m(&mut un)) }).map(|()| un)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sethostname(&self, name: &[u8]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sethostname(2)`.
            unsafe { niji_sys_sethostname(b(name), z(name.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setdomainname(&self, name: &[u8]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setdomainname(2)`.
            unsafe { niji_sys_setdomainname(b(name), z(name.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_reboot(&self, magic1: u32, magic2: u32, cmd: u32, arg: Option<KStr<'_>>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `reboot(2)`.
            unsafe { niji_sys_reboot(u(magic1), u(magic2), u(cmd), os(arg)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_syslog(&self, action: i32, buf: &mut [u8]) -> KResult<usize> {
        let n = i32::try_from(buf.len()).unwrap_or(i32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `syslog(2)`.
            unsafe { niji_sys_syslog(i64::from(action), bm(buf), i64::from(n)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_acct(&self, path: Option<KStr<'_>>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `acct(2)`.
            unsafe { niji_sys_acct(os(path)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_ioperm(&self, from: u64, num: u64, on: bool) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioperm(2)`.
            unsafe { niji_sys_ioperm(from as i64, num as i64, i64::from(on)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_iopl(&self, level: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `iopl(2)`.
            unsafe { niji_sys_iopl(u(level)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_modify_ldt_read(&self, func: u32, buf: &mut [u8]) -> KResult<usize> {
        if func != 0 && func != 2 {
            return Err(Errno::EINVAL);
        }
        // The kernel's result is an `int` in the low half of the register (an error such as
        // -EFAULT arrives as 0xfffffff2): read it as an `int` before decoding.
        size(i64::from(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `modify_ldt(2)`.
            unsafe { niji_sys_modify_ldt(u(func), bm(buf), z(buf.len())) } as i32))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_init_module(&self, image: &[u8], params: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `init_module(2)`.
            unsafe { niji_sys_init_module(b(image), z(image.len()), s(params)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_finit_module(&self, fd: Fd, params: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `finit_module(2)`.
            unsafe { niji_sys_finit_module(f(fd), s(params), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_delete_module(&self, name: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `delete_module(2)`.
            unsafe { niji_sys_delete_module(s(name), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_vhangup(&self) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `vhangup(2)`.
            unsafe { niji_sys_vhangup() })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_personality(&self, persona: u32) -> KResult<u32> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `personality(2)`.
            unsafe { niji_sys_personality(u(persona)) }).map(|v| v as u32)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_prctl_int(&self, opt: PrctlInt, a2: u64, a3: u64) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(opt.code()), a2 as i64, a3 as i64, 0, 0) }).map(|v| v as i64)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_prctl_get_int(&self, opt: PrctlIntOut) -> KResult<i32> {
        let mut v = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(opt.code()), xm(&mut v), 0, 0, 0) }).map(|()| v)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_prctl_set_name(&self, name: &[u8; 16]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(PR_SET_NAME), xc(name), 0, 0, 0) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_prctl_get_name(&self) -> KResult<[u8; 16]> {
        let mut name = [0u8; 16];
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `prctl(2)`.
            unsafe { niji_sys_prctl(u(PR_GET_NAME), xm(&mut name), 0, 0, 0) }).map(|()| name)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_unshare(&self, flags: u64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `unshare(2)`.
            unsafe { niji_sys_unshare(flags as i64) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setns(&self, fd: Fd, nstype: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setns(2)`.
            unsafe { niji_sys_setns(f(fd), u(nstype)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_ptrace(&self, op: PtraceOp, pid: i32, addr: u64, data: u64) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ptrace(2)`.
            unsafe { niji_sys_ptrace(u(op.code()), i64::from(pid), addr as i64, data as i64) }).map(|v| v as i64)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_ptrace_peek(&self, op: PtracePeek, pid: i32, addr: u64) -> KResult<u64> {
        let mut word = 0u64;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ptrace(2)`.
            unsafe { niji_sys_ptrace(u(op.code()), i64::from(pid), addr as i64, xm(&mut word)) }).map(|()| word)
    }

    // ------------------------------------------------------------ infallible
    #[inline(always)]
    pub(super) fn sys_getpid(&self) -> i32 {
        niji_sys_getpid() as i32
    }
    #[inline(always)]
    pub(super) fn sys_getppid(&self) -> i32 {
        niji_sys_getppid() as i32
    }
    #[inline(always)]
    pub(super) fn sys_gettid(&self) -> i32 {
        niji_sys_gettid() as i32
    }
    #[inline(always)]
    pub(super) fn sys_getuid(&self) -> u32 {
        niji_sys_getuid() as u32
    }
    #[inline(always)]
    pub(super) fn sys_geteuid(&self) -> u32 {
        niji_sys_geteuid() as u32
    }
    #[inline(always)]
    pub(super) fn sys_getgid(&self) -> u32 {
        niji_sys_getgid() as u32
    }
    #[inline(always)]
    pub(super) fn sys_getegid(&self) -> u32 {
        niji_sys_getegid() as u32
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setfsuid(&self, uid: u32) -> u32 {
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setfsuid(2)`.
        let r = unsafe { niji_sys_setfsuid(u(uid)) };
        r as u32
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setfsgid(&self, gid: u32) -> u32 {
        // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setfsgid(2)`.
        let r = unsafe { niji_sys_setfsgid(u(gid)) };
        r as u32
    }
    #[inline(always)]
    pub(super) fn sys_getpgrp(&self) -> i32 {
        niji_sys_getpgrp() as i32
    }
    #[inline(always)]
    pub(super) fn sys_sched_yield(&self) {
        let _ = niji_sys_sched_yield();
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sync(&self) {
        let _ =
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sync(2)`.
            unsafe { niji_sys_sync() };
    }
    #[inline(always)]
    pub(super) fn sys_umask(&self, mask: u32) -> u32 {
        niji_sys_umask(u(mask)) as u32
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_exit_group(&self, status: i32) -> ! {
        loop {
            let _ =
                // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `exit_group(2)`.
                unsafe { niji_sys_exit_group(i64::from(status)) };
        }
    }
    #[inline(always)]
    pub(super) fn sys_region_bytes<'a>(&self, region: &'a mut Region) -> Option<&'a mut [u8]> {
        conv::region_bytes(region)
    }
    #[inline(always)]
    pub(super) fn sys_region_words<'a>(&self, region: &'a Region) -> Option<&'a [AtomicU32]> {
        conv::region_words(region)
    }
}
