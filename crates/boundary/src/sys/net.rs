//! `Sys` implementation helpers for sockets, clocks, and timers.

use super::vdso::{V_CLOCK_GETRES, V_CLOCK_GETTIME, V_GETTIMEOFDAY, V_TIME, vdso_fn};
use super::*;

impl<const CP: bool> CSysImpl<CP> {
    // ------------------------------------------------------------ sockets
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_socket(&self, domain: u32, stype: u32, protocol: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `socket(2)`.
            unsafe { niji_sys_socket(u(domain), u(stype), u(protocol)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_socketpair(&self, domain: u32, stype: u32, protocol: u32) -> KResult<[Fd; 2]> {
        let mut sv = [0i32; 2];
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `socketpair(2)`.
            unsafe { niji_sys_socketpair(u(domain), u(stype), u(protocol), m(&mut sv)) }).map(|()| sv.map(Fd::new))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_bind(&self, fd: Fd, addr: &[u8]) -> KResult<()> {
        let n = u32::try_from(addr.len()).map_err(|_| Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `bind(2)`.
            unsafe { niji_sys_bind(f(fd), b(addr), u(n)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_listen(&self, fd: Fd, backlog: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `listen(2)`.
            unsafe { niji_sys_listen(f(fd), i64::from(backlog)) })
    }
    #[inline(always)]
    pub(super) fn sys_accept(&self, fd: Fd, peer: Option<&mut SockAddrBuf>) -> KResult<Fd> {
        // ARCH(x86_64): the accept call, as the reference issues for accept() (D-15.9); aarch64
        // uses accept4 with no flags.
        #[cfg(target_arch = "x86_64")]
        return accept_peer(peer, |a, l| sc!(nr::ACCEPT; f(fd), a, l));
        // ARCH(x86_64): non-x86_64 uses accept4 with flags 0.
        #[cfg(not(target_arch = "x86_64"))]
        self.accept4(fd, peer, 0)
    }
    #[inline(always)]
    pub(super) fn sys_accept4(&self, fd: Fd, peer: Option<&mut SockAddrBuf>, flags: u32) -> KResult<Fd> {
        accept_peer(peer, |a, l| sc!(nr::ACCEPT4; f(fd), a, l, u(flags)))
    }
    #[inline(always)]
    pub(super) fn sys_connect(&self, fd: Fd, addr: &[u8]) -> KResult<()> {
        let n = u32::try_from(addr.len()).map_err(|_| Errno::EINVAL)?;
        unit(sc!(nr::CONNECT; f(fd), b(addr), u(n)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_shutdown(&self, fd: Fd, how: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `shutdown(2)`.
            unsafe { niji_sys_shutdown(f(fd), u(how)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getsockname(&self, fd: Fd, addr: &mut SockAddrBuf) -> KResult<()> {
        let mut len = addr.capacity();
        let a = ptr::with_exposed_provenance_mut(addr.storage_addr());
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getsockname(2)`.
            unsafe { niji_sys_getsockname(f(fd), a, m(&mut len)) })?;
        addr.__set_len(len);
        Ok(())
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getpeername(&self, fd: Fd, addr: &mut SockAddrBuf) -> KResult<()> {
        let mut len = addr.capacity();
        let a = ptr::with_exposed_provenance_mut(addr.storage_addr());
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getpeername(2)`.
            unsafe { niji_sys_getpeername(f(fd), a, m(&mut len)) })?;
        addr.__set_len(len);
        Ok(())
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getsockopt(&self, fd: Fd, level: u32, name: u32, value: &mut [u8]) -> KResult<usize> {
        let mut len = u32::try_from(value.len()).unwrap_or(u32::MAX);
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getsockopt(2)`.
            unsafe { niji_sys_getsockopt(f(fd), u(level), u(name), bm(value), m(&mut len)) })?;
        Ok(len as usize)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setsockopt(&self, fd: Fd, level: SockLevel, name: u32, value: &[u8]) -> KResult<()> {
        let n = u32::try_from(value.len()).map_err(|_| Errno::EINVAL)?;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setsockopt(2)`.
            unsafe { niji_sys_setsockopt(f(fd), u(level.code()), u(name), b(value), u(n)) })
    }
    #[inline(always)]
    pub(super) fn sys_sendto(&self, fd: Fd, buf: &[u8], flags: u32, addr: Option<&[u8]>) -> KResult<usize> {
        let (a, n) = match addr {
            Some(a) => (b(a), u32::try_from(a.len()).map_err(|_| Errno::EINVAL)?),
            None => (ptr::null(), 0),
        };
        size(sc!(nr::SENDTO; f(fd), b(buf), z(buf.len()), u(flags), a, u(n)))
    }
    #[inline(always)]
    pub(super) fn sys_recvfrom(
        &self,
        fd: Fd,
        buf: &mut [u8],
        flags: u32,
        from: Option<&mut SockAddrBuf>,
    ) -> KResult<usize> {
        match from {
            None => size(sc!(nr::RECVFROM; f(fd), bm(buf), z(buf.len()), u(flags), ptr::null_mut(), ptr::null_mut())),
            Some(p) => {
                let mut len = p.capacity();
                let a = ptr::with_exposed_provenance_mut(p.storage_addr());
                let n = size(sc!(nr::RECVFROM; f(fd), bm(buf), z(buf.len()), u(flags), a, m(&mut len)))?;
                p.__set_len(len);
                Ok(n)
            }
        }
    }
    #[inline(always)]
    pub(super) fn sys_sendmsg(&self, fd: Fd, msg: &MsgHdr<'_>, flags: u32) -> KResult<usize> {
        size(sc!(nr::SENDMSG; f(fd), c(msg), u(flags)))
    }
    #[inline(always)]
    pub(super) fn sys_recvmsg(&self, fd: Fd, msg: &mut MsgHdrMut<'_>, flags: u32) -> KResult<usize> {
        size(sc!(nr::RECVMSG; f(fd), m(msg), u(flags)))
    }
    #[inline(always)]
    pub(super) fn sys_sendmmsg(&self, fd: Fd, msgs: &mut [MMsgHdr<'_>], flags: u32) -> KResult<usize> {
        let n = u32::try_from(msgs.len()).unwrap_or(u32::MAX);
        size(sc!(nr::SENDMMSG; f(fd), msgs.as_mut_ptr().cast(), u(n), u(flags)))
    }
    #[inline(always)]
    pub(super) fn sys_recvmmsg(
        &self,
        fd: Fd,
        msgs: &mut [MMsgHdrMut<'_>],
        flags: u32,
        timeout: Option<&mut Timespec>,
    ) -> KResult<usize> {
        let n = u32::try_from(msgs.len()).unwrap_or(u32::MAX);
        size(sc!(nr::RECVMMSG; f(fd), msgs.as_mut_ptr().cast(), u(n), u(flags), om(timeout)))
    }

    // ------------------------------------------------------------ time
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_clock_gettime(&self, clock: i32) -> KResult<Timespec> {
        match vdso_fn(V_CLOCK_GETTIME) {
            Some(func) => {
                let mut ts = Timespec::default();
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall2(func, i64::from(clock), m(&mut ts)) }).map(|()| ts)
            }
            None => self.clock_gettime_syscall(clock),
        }
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_clock_getres(&self, clock: i32) -> KResult<Timespec> {
        match vdso_fn(V_CLOCK_GETRES) {
            Some(func) => {
                let mut ts = Timespec::default();
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall2(func, i64::from(clock), m(&mut ts)) }).map(|()| ts)
            }
            None => self.clock_getres_syscall(clock),
        }
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_clock_settime(&self, clock: i32, ts: &Timespec) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_settime(2)`.
            unsafe { niji_sys_clock_settime(i64::from(clock), c(ts)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_clock_adjtime(&self, clock: i32, tx: &mut Timex) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `clock_adjtime(2)`.
            unsafe { niji_sys_clock_adjtime(i64::from(clock), m(tx)) })
    }
    #[inline(always)]
    pub(super) fn sys_clock_nanosleep(
        &self,
        clock: i32,
        flags: u32,
        req: &Timespec,
        rem: Option<&mut Timespec>,
    ) -> KResult<()> {
        unit(sc!(nr::CLOCK_NANOSLEEP; i64::from(clock), u(flags), c(req), om(rem)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_gettimeofday(&self) -> KResult<(Timeval, Timezone)> {
        match vdso_fn(V_GETTIMEOFDAY) {
            Some(func) => {
                let (mut tv, mut tz) = (Timeval::default(), Timezone::default());
                unit(
                    // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                    unsafe { ffi::niji_machine_vcall3(func, m(&mut tv), m(&mut tz), ptr::null_mut()) }).map(|()| (tv, tz))
            }
            None => self.gettimeofday_syscall(),
        }
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_settimeofday(&self, tv: Option<&Timeval>, tz: Option<&Timezone>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `settimeofday(2)`.
            unsafe { niji_sys_settimeofday(oc(tv), oc(tz)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_time(&self) -> KResult<i64> {
        match vdso_fn(V_TIME) {
            Some(func) => r(
                // UNSAFE(extern) SAFETY: vDSO function address was resolved from the kernel vDSO image with matching C ABI and valid buffer pointers.
                unsafe { ffi::niji_machine_vcall3(func, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()) }).map(|v| v as i64),
            None => self.time_syscall(),
        }
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_times(&self, buf: &mut Tms) -> KResult<u64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `times(2)`.
            unsafe { niji_sys_times(m(buf)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setitimer(&self, which: u32, new: &Itimerval) -> KResult<Itimerval> {
        let mut old = Itimerval::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setitimer(2)`.
            unsafe { niji_sys_setitimer(u(which), c(new), m(&mut old)) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getitimer(&self, which: u32) -> KResult<Itimerval> {
        let mut cur = Itimerval::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getitimer(2)`.
            unsafe { niji_sys_getitimer(u(which), m(&mut cur)) }).map(|()| cur)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_alarm(&self, seconds: u32) -> KResult<u32> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `alarm(2)`.
            unsafe { niji_sys_alarm(u(seconds)) }).map(|v| v as u32)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timer_create(&self, clock: i32, event: Option<&SigEvent>) -> KResult<i32> {
        let mut id = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_create(2)`.
            unsafe { niji_sys_timer_create(i64::from(clock), oc(event), m(&mut id)) }).map(|()| id)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timer_settime(&self, id: i32, flags: u32, new: &Itimerspec) -> KResult<Itimerspec> {
        let mut old = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_settime(2)`.
            unsafe { niji_sys_timer_settime(i64::from(id), u(flags), c(new), m(&mut old)) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timer_gettime(&self, id: i32) -> KResult<Itimerspec> {
        let mut cur = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_gettime(2)`.
            unsafe { niji_sys_timer_gettime(i64::from(id), m(&mut cur)) }).map(|()| cur)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timer_getoverrun(&self, id: i32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_getoverrun(2)`.
            unsafe { niji_sys_timer_getoverrun(i64::from(id)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timer_delete(&self, id: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timer_delete(2)`.
            unsafe { niji_sys_timer_delete(i64::from(id)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timerfd_create(&self, clock: i32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timerfd_create(2)`.
            unsafe { niji_sys_timerfd_create(i64::from(clock), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timerfd_settime(&self, fd: Fd, flags: u32, new: &Itimerspec) -> KResult<Itimerspec> {
        let mut old = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timerfd_settime(2)`.
            unsafe { niji_sys_timerfd_settime(f(fd), u(flags), c(new), m(&mut old)) }).map(|()| old)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_timerfd_gettime(&self, fd: Fd) -> KResult<Itimerspec> {
        let mut cur = Itimerspec::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `timerfd_gettime(2)`.
            unsafe { niji_sys_timerfd_gettime(f(fd), m(&mut cur)) }).map(|()| cur)
    }
}
