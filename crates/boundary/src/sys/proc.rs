//! `Sys` implementation helpers for process lifecycle, credentials, signals, memory, and thread sync.

use super::*;

impl<const CP: bool> CSysImpl<CP> {
    // ------------------------------------------------------------ process lifecycle
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_execve(&self, path: KStr<'_>, argv: &KPtrArray<'_>, envp: &KPtrArray<'_>) -> KResult<Infallible> {
        Err(r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `execve(2)`.
            unsafe { niji_sys_execve(s(path), addr_ptr(argv.addr()), addr_ptr(envp.addr())) }).err().unwrap_or(Errno::EINVAL))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_execveat(
        &self,
        dir: Fd,
        path: KStr<'_>,
        argv: &KPtrArray<'_>,
        envp: &KPtrArray<'_>,
        flags: u32,
    ) -> KResult<Infallible> {
        Err(r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `execveat(2)`.
            unsafe { niji_sys_execveat(f(dir), s(path), addr_ptr(argv.addr()), addr_ptr(envp.addr()), u(flags)) }).err().unwrap_or(Errno::EINVAL))
    }
    #[inline(always)]
    pub(super) fn sys_wait4(&self, pid: i32, options: u32, usage: Option<&mut Rusage>) -> KResult<(i32, i32)> {
        let mut status = 0i32;
        int(sc!(nr::WAIT4; i64::from(pid), m(&mut status), u(options), om(usage))).map(|p| (p, status))
    }
    #[inline(always)]
    pub(super) fn sys_waitid(
        &self,
        idtype: u32,
        id: i32,
        info: &mut SigInfo,
        options: u32,
        usage: Option<&mut Rusage>,
    ) -> KResult<()> {
        unit(sc!(nr::WAITID; u(idtype), i64::from(id), m(info), u(options), om(usage)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pidfd_open(&self, pid: i32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pidfd_open(2)`.
            unsafe { niji_sys_pidfd_open(i64::from(pid), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pidfd_getfd(&self, pidfd: Fd, target: i32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pidfd_getfd(2)`.
            unsafe { niji_sys_pidfd_getfd(f(pidfd), i64::from(target), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pidfd_send_signal(&self, pidfd: Fd, sig: i32, info: Option<&SigInfo>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pidfd_send_signal(2)`.
            unsafe { niji_sys_pidfd_send_signal(f(pidfd), i64::from(sig), oc(info), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_set_tid_address(&self, word: &'static AtomicU32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `set_tid_address(2)`.
            unsafe { niji_sys_set_tid_address(word.as_ptr().cast()) })
    }

    // ------------------------------------------------------------ credentials
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getresuid(&self) -> KResult<(u32, u32, u32)> {
        let (mut a, mut b2, mut c2) = (0u32, 0u32, 0u32);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getresuid(2)`.
            unsafe { niji_sys_getresuid(m(&mut a), m(&mut b2), m(&mut c2)) }).map(|()| (a, b2, c2))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getresgid(&self) -> KResult<(u32, u32, u32)> {
        let (mut a, mut b2, mut c2) = (0u32, 0u32, 0u32);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getresgid(2)`.
            unsafe { niji_sys_getresgid(m(&mut a), m(&mut b2), m(&mut c2)) }).map(|()| (a, b2, c2))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setuid(&self, uid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setuid(2)`.
            unsafe { niji_sys_setuid(u(uid)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setgid(&self, gid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setgid(2)`.
            unsafe { niji_sys_setgid(u(gid)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setreuid(&self, ruid: u32, euid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setreuid(2)`.
            unsafe { niji_sys_setreuid(u(ruid), u(euid)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setregid(&self, rgid: u32, egid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setregid(2)`.
            unsafe { niji_sys_setregid(u(rgid), u(egid)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setresuid(&self, r0: u32, e: u32, s0: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setresuid(2)`.
            unsafe { niji_sys_setresuid(u(r0), u(e), u(s0)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setresgid(&self, r0: u32, e: u32, s0: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setresgid(2)`.
            unsafe { niji_sys_setresgid(u(r0), u(e), u(s0)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getgroups(&self, list: &mut [u32]) -> KResult<usize> {
        let n = i32::try_from(list.len()).unwrap_or(i32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getgroups(2)`.
            unsafe { niji_sys_getgroups(i64::from(n), list.as_mut_ptr().cast()) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setgroups(&self, list: &[u32]) -> KResult<()> {
        let n = i32::try_from(list.len()).map_err(|_| Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setgroups(2)`.
            unsafe { niji_sys_setgroups(i64::from(n), list.as_ptr().cast()) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_capget(&self, hdr: &mut CapHeader, data: Option<&mut [CapData; 2]>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `capget(2)`.
            unsafe { niji_sys_capget(m(hdr), om(data)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_capset(&self, hdr: &mut CapHeader, data: &[CapData; 2]) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `capset(2)`.
            unsafe { niji_sys_capset(m(hdr), c(data)) })
    }

    // ------------------------------------------------------------ sessions
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setsid(&self) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setsid(2)`.
            unsafe { niji_sys_setsid() })
    }
    #[inline(always)]
    pub(super) fn sys_getsid(&self, pid: i32) -> KResult<i32> {
        int(niji_sys_getsid(i64::from(pid)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setpgid(&self, pid: i32, pgid: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setpgid(2)`.
            unsafe { niji_sys_setpgid(i64::from(pid), i64::from(pgid)) })
    }
    #[inline(always)]
    pub(super) fn sys_getpgid(&self, pid: i32) -> KResult<i32> {
        int(niji_sys_getpgid(i64::from(pid)))
    }

    // ------------------------------------------------------------ signals
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sigaction_get(&self, sig: i32) -> KResult<KSigAction> {
        let mut old = KSigAction::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigaction(2)`.
            unsafe { niji_sys_rt_sigaction(i64::from(sig), ptr::null(), m(&mut old), SIGSET_SIZE) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sigaction_set(
        &self,
        sig: i32,
        disposition: Disposition,
        flags: u64,
        mask: SigSet,
    ) -> KResult<KSigAction> {
        let handler = match disposition {
            Disposition::Default => SIG_DFL,
            Disposition::Ignore => SIG_IGN,
        };
        let new = KSigAction { handler, flags: flags & !SA_RESTORER, restorer: 0, mask };
        let mut old = KSigAction::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigaction(2)`.
            unsafe { niji_sys_rt_sigaction(i64::from(sig), c(&new), m(&mut old), SIGSET_SIZE) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sigprocmask(&self, how: u32, set: Option<&SigSet>) -> KResult<SigSet> {
        let mut old = SigSet::empty();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigprocmask(2)`.
            unsafe { niji_sys_rt_sigprocmask(u(how), oc(set), m(&mut old), SIGSET_SIZE) }).map(|()| old)
    }
    #[inline(always)]
    pub(super) fn sys_sigsuspend(&self, mask: &SigSet) -> KResult<()> {
        unit(sc!(nr::RT_SIGSUSPEND; c(mask), SIGSET_SIZE))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sigpending(&self) -> KResult<SigSet> {
        let mut set = SigSet::empty();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigpending(2)`.
            unsafe { niji_sys_rt_sigpending(m(&mut set), SIGSET_SIZE) }).map(|()| set)
    }
    #[inline(always)]
    pub(super) fn sys_sigtimedwait(
        &self,
        set: &SigSet,
        info: Option<&mut SigInfo>,
        timeout: Option<&Timespec>,
    ) -> KResult<i32> {
        int(sc!(nr::RT_SIGTIMEDWAIT; c(set), om(info), oc(timeout), SIGSET_SIZE))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sigqueueinfo(&self, pid: i32, sig: i32, info: &SigInfo) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_sigqueueinfo(2)`.
            unsafe { niji_sys_rt_sigqueueinfo(i64::from(pid), i64::from(sig), c(info)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tgsigqueueinfo(&self, tgid: i32, tid: i32, sig: i32, info: &SigInfo) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rt_tgsigqueueinfo(2)`.
            unsafe { niji_sys_rt_tgsigqueueinfo(i64::from(tgid), i64::from(tid), i64::from(sig), c(info)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_kill(&self, pid: i32, sig: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `kill(2)`.
            unsafe { niji_sys_kill(i64::from(pid), i64::from(sig)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tgkill(&self, tgid: i32, tid: i32, sig: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `tgkill(2)`.
            unsafe { niji_sys_tgkill(i64::from(tgid), i64::from(tid), i64::from(sig)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sigaltstack_get(&self) -> KResult<StackT> {
        let mut old = StackT::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sigaltstack(2)`.
            unsafe { niji_sys_sigaltstack(ptr::null(), m(&mut old)) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sigaltstack_disable(&self) -> KResult<StackT> {
        let mut new = StackT::default();
        new.flags = SS_DISABLE;
        let mut old = StackT::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sigaltstack(2)`.
            unsafe { niji_sys_sigaltstack(c(&new), m(&mut old)) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_signalfd(&self, fd: Option<Fd>, mask: &SigSet, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `signalfd4(2)`.
            unsafe { niji_sys_signalfd4(fd.map_or(-1, f), c(mask), SIGSET_SIZE, u(flags)) })
    }
    #[inline(always)]
    pub(super) fn sys_pause(&self) -> KResult<()> {
        unit(sc!(nr::PAUSE; ))
    }

    // ------------------------------------------------------------ memory
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mmap(
        &self,
        hint: usize,
        len: usize,
        prot: u32,
        flags: u32,
        fd: Option<Fd>,
        offset: i64,
    ) -> KResult<Region> {
        if flags & MAP_FIXED != 0 || prot & !PROT_VALID != 0 {
            return Err(Errno::EINVAL);
        }
        let anon = fd.is_none() || flags & MAP_ANONYMOUS != 0;
        let flags = if anon { flags | MAP_ANONYMOUS } else { flags };
        let fdv = if anon { -1 } else { fd.map_or(-1, f) };
        let rounded = page_round(len)?;
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mmap(2)`.
            unsafe { niji_sys_mmap(z(hint), z(len), u(prot), u(flags), fdv, offset) })? as usize;
        let shared = flags & 0x3 != MAP_PRIVATE;
        let kind = if flags & (MAP_GROWSDOWN | MAP_HUGETLB) != 0 {
            RegionKind::Special
        } else if !anon {
            RegionKind::File
        } else if shared {
            RegionKind::AnonShared
        } else {
            RegionKind::AnonPrivate
        };
        Ok(Region::__from_kernel(addr, rounded, prot, kind))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_munmap(&self, region: Region) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `munmap(2)`.
            unsafe { niji_sys_munmap(z(region.addr()), z(region.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mprotect(&self, region: &mut Region, prot: u32) -> KResult<()> {
        if prot & !PROT_VALID != 0 {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mprotect(2)`.
            unsafe { niji_sys_mprotect(z(region.addr()), z(region.len()), u(prot)) })?;
        let (a, l, k) = (region.addr(), region.len(), region.pkey());
        region.__kernel_update(a, l, prot, k);
        Ok(())
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mremap(&self, region: &mut Region, new_len: usize, may_move: bool) -> KResult<()> {
        let rounded = page_round(new_len)?;
        let flags = if may_move { MREMAP_MAYMOVE } else { 0 };
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mremap(2)`.
            unsafe { niji_sys_mremap(z(region.addr()), z(region.len()), z(new_len), u(flags), 0) })? as usize;
        let (p, k) = (region.prot(), region.pkey());
        region.__kernel_update(addr, rounded, p, k);
        Ok(())
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_madvise(&self, region: &mut Region, advice: Advice) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `madvise(2)`.
            unsafe { niji_sys_madvise(z(region.addr()), z(region.len()), u(advice.code())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_msync(&self, region: &Region, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `msync(2)`.
            unsafe { niji_sys_msync(z(region.addr()), z(region.len()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mincore(&self, region: &Region, vec: &mut [u8]) -> KResult<()> {
        if vec.len() < region.len().div_ceil(PAGE_SIZE) {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mincore(2)`.
            unsafe { niji_sys_mincore(z(region.addr()), z(region.len()), bm(vec)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mlock(&self, region: &Region) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mlock(2)`.
            unsafe { niji_sys_mlock(z(region.addr()), z(region.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mlock2(&self, region: &Region, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mlock2(2)`.
            unsafe { niji_sys_mlock2(z(region.addr()), z(region.len()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_munlock(&self, region: &Region) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `munlock(2)`.
            unsafe { niji_sys_munlock(z(region.addr()), z(region.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mlockall(&self, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mlockall(2)`.
            unsafe { niji_sys_mlockall(u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_munlockall(&self) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `munlockall(2)`.
            unsafe { niji_sys_munlockall() })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_remap_file_pages(&self, region: &Region, pgoff: usize) -> KResult<()> {
        if region.kind() != RegionKind::File {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `remap_file_pages(2)`.
            unsafe { niji_sys_remap_file_pages(z(region.addr()), z(region.len()), 0, z(pgoff), 0) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_memfd_create(&self, name: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `memfd_create(2)`.
            unsafe { niji_sys_memfd_create(s(name), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pkey_alloc(&self, flags: u32, access: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pkey_alloc(2)`.
            unsafe { niji_sys_pkey_alloc(u(flags), u(access)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pkey_free(&self, key: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pkey_free(2)`.
            unsafe { niji_sys_pkey_free(i64::from(key)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pkey_mprotect(&self, region: &mut Region, prot: u32, key: i32) -> KResult<()> {
        if prot & !PROT_VALID != 0 {
            return Err(Errno::EINVAL);
        }
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pkey_mprotect(2)`.
            unsafe { niji_sys_pkey_mprotect(z(region.addr()), z(region.len()), u(prot), i64::from(key)) })?;
        let (a, l) = (region.addr(), region.len());
        region.__kernel_update(a, l, prot, key.max(0));
        Ok(())
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_process_madvise(
        &self,
        pidfd: Fd,
        ranges: &[RemoteIoVec],
        advice: RemoteAdvice,
        flags: u32,
    ) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `process_madvise(2)`.
            unsafe { niji_sys_process_madvise(f(pidfd), ranges.as_ptr().cast(), z(ranges.len()), u(advice.code()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_process_mrelease(&self, pidfd: Fd, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `process_mrelease(2)`.
            unsafe { niji_sys_process_mrelease(f(pidfd), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_process_vm_readv(
        &self,
        pid: i32,
        local: &mut [IoVecMut<'_>],
        remote: &[RemoteIoVec],
        flags: u32,
    ) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `process_vm_readv(2)`.
            unsafe { niji_sys_process_vm_readv(i64::from(pid), local.as_ptr().cast(), z(local.len()), remote.as_ptr().cast(), z(remote.len()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_map_shadow_stack(&self, hint: usize, size_: usize, flags: u32) -> KResult<Region> {
        let rounded = page_round(size_)?;
        let addr = r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `map_shadow_stack(2)`.
            unsafe { niji_sys_map_shadow_stack(z(hint), z(size_), u(flags)) })? as usize;
        Ok(Region::__from_kernel(addr, rounded, PROT_READ, RegionKind::ShadowStack))
    }

    // ------------------------------------------------------------ futexes, threads
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_futex(
        &self,
        word: &AtomicU32,
        op: u32,
        val: u32,
        arg: FutexArg<'_>,
        word2: Option<&AtomicU32>,
        val3: u32,
    ) -> KResult<i64> {
        let a4: *const c_void = match arg {
            FutexArg::None => ptr::null(),
            FutexArg::Timeout(t) => c(t),
            FutexArg::Val2(v) => ptr::without_provenance(v as usize),
        };
        let w2 = word2.map_or(ptr::null_mut(), |w| w.as_ptr().cast());
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `futex(2)`.
            unsafe { niji_sys_futex(word.as_ptr().cast(), u(op), u(val), a4, w2, u(val3)) }).map(|v| v as i64)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_rseq(&self, area: &'static Rseq, flags: u32, sig: u32) -> KResult<()> {
        let p = ptr::from_ref(area).cast_mut().cast();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `rseq(2)`.
            unsafe { niji_sys_rseq(p, z(size_of::<Rseq>()), u(flags), u(sig)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_arch_prctl_get(&self, which: ArchGet) -> KResult<u64> {
        let mut v = 0u64;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
            unsafe { niji_sys_arch_prctl(u(which.code()), xm(&mut v)) }).map(|()| v)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_arch_prctl_get_cpuid(&self) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
            unsafe { niji_sys_arch_prctl(u(ARCH_GET_CPUID), 0) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_arch_prctl_set_cpuid(&self, enable: bool) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `arch_prctl(2)`.
            unsafe { niji_sys_arch_prctl(0x1012, i64::from(enable)) })
    }
}
