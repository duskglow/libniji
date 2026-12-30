//! [`Sys`] trait implementation for [`CSysImpl`], delegating each domain to its submodule.

use super::*;

impl<const CP: bool> Sys for CSysImpl<CP> {

    // ------------------------------------------------------------ process lifecycle
    fn execve(&self, path: KStr<'_>, argv: &KPtrArray<'_>, envp: &KPtrArray<'_>) -> KResult<Infallible> {
        self.sys_execve(path, argv, envp)
    }
    fn execveat(
        &self,
        dir: Fd,
        path: KStr<'_>,
        argv: &KPtrArray<'_>,
        envp: &KPtrArray<'_>,
        flags: u32,
    ) -> KResult<Infallible> {
        self.sys_execveat(dir, path, argv, envp, flags)
    }
    fn wait4(&self, pid: i32, options: u32, usage: Option<&mut Rusage>) -> KResult<(i32, i32)> {
        self.sys_wait4(pid, options, usage)
    }
    fn waitid(
        &self,
        idtype: u32,
        id: i32,
        info: &mut SigInfo,
        options: u32,
        usage: Option<&mut Rusage>,
    ) -> KResult<()> {
        self.sys_waitid(idtype, id, info, options, usage)
    }
    fn pidfd_open(&self, pid: i32, flags: u32) -> KResult<Fd> { self.sys_pidfd_open(pid, flags) }
    fn pidfd_getfd(&self, pidfd: Fd, target: i32, flags: u32) -> KResult<Fd> {
        self.sys_pidfd_getfd(pidfd, target, flags)
    }
    fn pidfd_send_signal(&self, pidfd: Fd, sig: i32, info: Option<&SigInfo>, flags: u32) -> KResult<()> {
        self.sys_pidfd_send_signal(pidfd, sig, info, flags)
    }
    fn set_tid_address(&self, word: &'static AtomicU32) -> KResult<i32> { self.sys_set_tid_address(word) }

    // ------------------------------------------------------------ credentials
    fn getresuid(&self) -> KResult<(u32, u32, u32)> { self.sys_getresuid() }
    fn getresgid(&self) -> KResult<(u32, u32, u32)> { self.sys_getresgid() }
    fn setuid(&self, uid: u32) -> KResult<()> { self.sys_setuid(uid) }
    fn setgid(&self, gid: u32) -> KResult<()> { self.sys_setgid(gid) }
    fn setreuid(&self, ruid: u32, euid: u32) -> KResult<()> { self.sys_setreuid(ruid, euid) }
    fn setregid(&self, rgid: u32, egid: u32) -> KResult<()> { self.sys_setregid(rgid, egid) }
    fn setresuid(&self, r0: u32, e: u32, s0: u32) -> KResult<()> { self.sys_setresuid(r0, e, s0) }
    fn setresgid(&self, r0: u32, e: u32, s0: u32) -> KResult<()> { self.sys_setresgid(r0, e, s0) }
    fn getgroups(&self, list: &mut [u32]) -> KResult<usize> { self.sys_getgroups(list) }
    fn setgroups(&self, list: &[u32]) -> KResult<()> { self.sys_setgroups(list) }
    fn capget(&self, hdr: &mut CapHeader, data: Option<&mut [CapData; 2]>) -> KResult<()> { self.sys_capget(hdr, data) }
    fn capset(&self, hdr: &mut CapHeader, data: &[CapData; 2]) -> KResult<()> { self.sys_capset(hdr, data) }

    // ------------------------------------------------------------ sessions
    fn setsid(&self) -> KResult<i32> { self.sys_setsid() }
    fn getsid(&self, pid: i32) -> KResult<i32> { self.sys_getsid(pid) }
    fn setpgid(&self, pid: i32, pgid: i32) -> KResult<()> { self.sys_setpgid(pid, pgid) }
    fn getpgid(&self, pid: i32) -> KResult<i32> { self.sys_getpgid(pid) }

    // ------------------------------------------------------------ signals
    fn sigaction_get(&self, sig: i32) -> KResult<KSigAction> { self.sys_sigaction_get(sig) }
    fn sigaction_set(&self, sig: i32, disposition: Disposition, flags: u64, mask: SigSet) -> KResult<KSigAction> {
        self.sys_sigaction_set(sig, disposition, flags, mask)
    }
    fn sigprocmask(&self, how: u32, set: Option<&SigSet>) -> KResult<SigSet> { self.sys_sigprocmask(how, set) }
    fn sigsuspend(&self, mask: &SigSet) -> KResult<()> { self.sys_sigsuspend(mask) }
    fn sigpending(&self) -> KResult<SigSet> { self.sys_sigpending() }
    fn sigtimedwait(&self, set: &SigSet, info: Option<&mut SigInfo>, timeout: Option<&Timespec>) -> KResult<i32> {
        self.sys_sigtimedwait(set, info, timeout)
    }
    fn sigqueueinfo(&self, pid: i32, sig: i32, info: &SigInfo) -> KResult<()> { self.sys_sigqueueinfo(pid, sig, info) }
    fn tgsigqueueinfo(&self, tgid: i32, tid: i32, sig: i32, info: &SigInfo) -> KResult<()> {
        self.sys_tgsigqueueinfo(tgid, tid, sig, info)
    }
    fn kill(&self, pid: i32, sig: i32) -> KResult<()> { self.sys_kill(pid, sig) }
    fn tgkill(&self, tgid: i32, tid: i32, sig: i32) -> KResult<()> { self.sys_tgkill(tgid, tid, sig) }
    fn sigaltstack_get(&self) -> KResult<StackT> { self.sys_sigaltstack_get() }
    fn sigaltstack_disable(&self) -> KResult<StackT> { self.sys_sigaltstack_disable() }
    fn signalfd(&self, fd: Option<Fd>, mask: &SigSet, flags: u32) -> KResult<Fd> { self.sys_signalfd(fd, mask, flags) }
    fn pause(&self) -> KResult<()> { self.sys_pause() }

    // ------------------------------------------------------------ memory
    fn mmap(&self, hint: usize, len: usize, prot: u32, flags: u32, fd: Option<Fd>, offset: i64) -> KResult<Region> {
        self.sys_mmap(hint, len, prot, flags, fd, offset)
    }
    fn munmap(&self, region: Region) -> KResult<()> { self.sys_munmap(region) }
    fn mprotect(&self, region: &mut Region, prot: u32) -> KResult<()> { self.sys_mprotect(region, prot) }
    fn mremap(&self, region: &mut Region, new_len: usize, may_move: bool) -> KResult<()> {
        self.sys_mremap(region, new_len, may_move)
    }
    fn madvise(&self, region: &mut Region, advice: Advice) -> KResult<()> { self.sys_madvise(region, advice) }
    fn msync(&self, region: &Region, flags: u32) -> KResult<()> { self.sys_msync(region, flags) }
    fn mincore(&self, region: &Region, vec: &mut [u8]) -> KResult<()> { self.sys_mincore(region, vec) }
    fn mlock(&self, region: &Region) -> KResult<()> { self.sys_mlock(region) }
    fn mlock2(&self, region: &Region, flags: u32) -> KResult<()> { self.sys_mlock2(region, flags) }
    fn munlock(&self, region: &Region) -> KResult<()> { self.sys_munlock(region) }
    fn mlockall(&self, flags: u32) -> KResult<()> { self.sys_mlockall(flags) }
    fn munlockall(&self) -> KResult<()> { self.sys_munlockall() }
    fn remap_file_pages(&self, region: &Region, pgoff: usize) -> KResult<()> {
        self.sys_remap_file_pages(region, pgoff)
    }
    fn memfd_create(&self, name: KStr<'_>, flags: u32) -> KResult<Fd> { self.sys_memfd_create(name, flags) }
    fn pkey_alloc(&self, flags: u32, access: u32) -> KResult<i32> { self.sys_pkey_alloc(flags, access) }
    fn pkey_free(&self, key: i32) -> KResult<()> { self.sys_pkey_free(key) }
    fn pkey_mprotect(&self, region: &mut Region, prot: u32, key: i32) -> KResult<()> {
        self.sys_pkey_mprotect(region, prot, key)
    }
    fn process_madvise(&self, pidfd: Fd, ranges: &[RemoteIoVec], advice: RemoteAdvice, flags: u32) -> KResult<usize> {
        self.sys_process_madvise(pidfd, ranges, advice, flags)
    }
    fn process_mrelease(&self, pidfd: Fd, flags: u32) -> KResult<()> { self.sys_process_mrelease(pidfd, flags) }
    fn process_vm_readv(
        &self,
        pid: i32,
        local: &mut [IoVecMut<'_>],
        remote: &[RemoteIoVec],
        flags: u32,
    ) -> KResult<usize> {
        self.sys_process_vm_readv(pid, local, remote, flags)
    }
    fn map_shadow_stack(&self, hint: usize, size_: usize, flags: u32) -> KResult<Region> {
        self.sys_map_shadow_stack(hint, size_, flags)
    }

    // ------------------------------------------------------------ futexes, threads
    fn futex(
        &self,
        word: &AtomicU32,
        op: u32,
        val: u32,
        arg: FutexArg<'_>,
        word2: Option<&AtomicU32>,
        val3: u32,
    ) -> KResult<i64> {
        self.sys_futex(word, op, val, arg, word2, val3)
    }
    fn rseq(&self, area: &'static Rseq, flags: u32, sig: u32) -> KResult<()> { self.sys_rseq(area, flags, sig) }
    fn arch_prctl_get(&self, which: ArchGet) -> KResult<u64> { self.sys_arch_prctl_get(which) }
    fn arch_prctl_get_cpuid(&self) -> KResult<i32> { self.sys_arch_prctl_get_cpuid() }
    fn arch_prctl_set_cpuid(&self, enable: bool) -> KResult<()> { self.sys_arch_prctl_set_cpuid(enable) }

    // ------------------------------------------------------------ descriptors
    fn openat(&self, dir: Fd, path: KStr<'_>, flags: u32, mode: u32) -> KResult<Fd> {
        self.sys_openat(dir, path, flags, mode)
    }
    fn openat2(&self, dir: Fd, path: KStr<'_>, how: &OpenHow) -> KResult<Fd> { self.sys_openat2(dir, path, how) }
    fn open_by_handle_at(&self, mount_fd: Fd, handle: &FileHandle, flags: u32) -> KResult<Fd> {
        self.sys_open_by_handle_at(mount_fd, handle, flags)
    }
    fn name_to_handle_at(&self, dir: Fd, path: KStr<'_>, handle: &mut FileHandle, flags: u32) -> KResult<i32> {
        self.sys_name_to_handle_at(dir, path, handle, flags)
    }
    fn close(&self, fd: Fd) -> KResult<()> { self.sys_close(fd) }
    fn close_range(&self, first: u32, last: u32, flags: u32) -> KResult<()> { self.sys_close_range(first, last, flags) }
    fn dup(&self, fd: Fd) -> KResult<Fd> { self.sys_dup(fd) }
    fn dup2(&self, old: Fd, new: Fd) -> KResult<Fd> { self.sys_dup2(old, new) }
    fn dup3(&self, old: Fd, new: Fd, flags: u32) -> KResult<Fd> { self.sys_dup3(old, new, flags) }
    fn fcntl_int(&self, fd: Fd, cmd: FcntlInt, arg: i64) -> KResult<i64> { self.sys_fcntl_int(fd, cmd, arg) }
    fn fcntl_lock(&self, fd: Fd, cmd: FcntlLock, lock: &mut Flock) -> KResult<()> { self.sys_fcntl_lock(fd, cmd, lock) }
    fn fcntl_owner_ex(&self, fd: Fd, set: bool, owner: &mut FOwnerEx) -> KResult<()> {
        self.sys_fcntl_owner_ex(fd, set, owner)
    }
    fn fcntl_hint(&self, fd: Fd, cmd: FcntlHint, hint: &mut u64) -> KResult<()> { self.sys_fcntl_hint(fd, cmd, hint) }
    fn ioctl_none(&self, fd: Fd, req: IoctlNone) -> KResult<i64> { self.sys_ioctl_none(fd, req) }
    fn ioctl_int(&self, fd: Fd, req: IoctlIntArg, arg: i64) -> KResult<i64> { self.sys_ioctl_int(fd, req, arg) }
    fn ioctl_get_int(&self, fd: Fd, req: IoctlIntOut) -> KResult<i32> { self.sys_ioctl_get_int(fd, req) }
    fn ioctl_set_int(&self, fd: Fd, req: IoctlIntIn, value: i32) -> KResult<i64> {
        self.sys_ioctl_set_int(fd, req, value)
    }
    fn tcgets(&self, fd: Fd) -> KResult<KTermios> { self.sys_tcgets(fd) }
    fn tcsets(&self, fd: Fd, when: TcSet, t: &KTermios) -> KResult<()> { self.sys_tcsets(fd, when, t) }
    fn tcgets2(&self, fd: Fd) -> KResult<KTermios2> { self.sys_tcgets2(fd) }
    fn tcsets2(&self, fd: Fd, when: TcSet2, t: &KTermios2) -> KResult<()> { self.sys_tcsets2(fd, when, t) }
    fn tiocgwinsz(&self, fd: Fd) -> KResult<Winsize> { self.sys_tiocgwinsz(fd) }
    fn tiocswinsz(&self, fd: Fd, ws: &Winsize) -> KResult<()> { self.sys_tiocswinsz(fd, ws) }
    fn fsverity_enable(&self, fd: Fd, hash_alg: u32, block_size: u32) -> KResult<()> {
        self.sys_fsverity_enable(fd, hash_alg, block_size)
    }
    fn pipe2(&self, flags: u32) -> KResult<[Fd; 2]> { self.sys_pipe2(flags) }

    // ------------------------------------------------------------ data transfer
    fn read(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> { self.sys_read(fd, buf) }
    fn write(&self, fd: Fd, buf: &[u8]) -> KResult<usize> { self.sys_write(fd, buf) }
    fn pread(&self, fd: Fd, buf: &mut [u8], offset: i64) -> KResult<usize> { self.sys_pread(fd, buf, offset) }
    fn pwrite(&self, fd: Fd, buf: &[u8], offset: i64) -> KResult<usize> { self.sys_pwrite(fd, buf, offset) }
    fn readv(&self, fd: Fd, iov: &mut [IoVecMut<'_>]) -> KResult<usize> { self.sys_readv(fd, iov) }
    fn writev(&self, fd: Fd, iov: &[IoVec<'_>]) -> KResult<usize> { self.sys_writev(fd, iov) }
    fn preadv(&self, fd: Fd, iov: &mut [IoVecMut<'_>], offset: i64) -> KResult<usize> {
        self.sys_preadv(fd, iov, offset)
    }
    fn pwritev(&self, fd: Fd, iov: &[IoVec<'_>], offset: i64) -> KResult<usize> { self.sys_pwritev(fd, iov, offset) }
    fn preadv2(&self, fd: Fd, iov: &mut [IoVecMut<'_>], offset: i64, flags: u32) -> KResult<usize> {
        self.sys_preadv2(fd, iov, offset, flags)
    }
    fn pwritev2(&self, fd: Fd, iov: &[IoVec<'_>], offset: i64, flags: u32) -> KResult<usize> {
        self.sys_pwritev2(fd, iov, offset, flags)
    }
    fn lseek(&self, fd: Fd, offset: i64, whence: u32) -> KResult<u64> { self.sys_lseek(fd, offset, whence) }
    fn sendfile(&self, out: Fd, input: Fd, offset: Option<&mut i64>, count: usize) -> KResult<usize> {
        self.sys_sendfile(out, input, offset, count)
    }
    fn copy_file_range(
        &self,
        input: Fd,
        in_off: Option<&mut i64>,
        out: Fd,
        out_off: Option<&mut i64>,
        len: usize,
        flags: u32,
    ) -> KResult<usize> {
        self.sys_copy_file_range(input, in_off, out, out_off, len, flags)
    }
    fn splice(
        &self,
        input: Fd,
        in_off: Option<&mut i64>,
        out: Fd,
        out_off: Option<&mut i64>,
        len: usize,
        flags: u32,
    ) -> KResult<usize> {
        self.sys_splice(input, in_off, out, out_off, len, flags)
    }
    fn tee(&self, input: Fd, out: Fd, len: usize, flags: u32) -> KResult<usize> { self.sys_tee(input, out, len, flags) }
    fn vmsplice(&self, fd: Fd, iov: &mut [IoVecMut<'_>], flags: u32) -> KResult<usize> {
        self.sys_vmsplice(fd, iov, flags)
    }
    fn readahead(&self, fd: Fd, offset: i64, count: usize) -> KResult<()> { self.sys_readahead(fd, offset, count) }

    // ------------------------------------------------------------ readiness, events
    fn pselect6(
        &self,
        nfds: u32,
        read: Option<&mut FdSet>,
        write: Option<&mut FdSet>,
        except: Option<&mut FdSet>,
        timeout: Option<&mut Timespec>,
        mask: Option<&SigSet>,
    ) -> KResult<usize> {
        self.sys_pselect6(nfds, read, write, except, timeout, mask)
    }
    fn ppoll(&self, fds: &mut [PollFd], timeout: Option<&mut Timespec>, mask: Option<&SigSet>) -> KResult<usize> {
        self.sys_ppoll(fds, timeout, mask)
    }
    fn epoll_create1(&self, flags: u32) -> KResult<Fd> { self.sys_epoll_create1(flags) }
    fn epoll_ctl(&self, ep: Fd, op: u32, fd: Fd, event: Option<&EpollEvent>) -> KResult<()> {
        self.sys_epoll_ctl(ep, op, fd, event)
    }
    fn epoll_pwait(&self, ep: Fd, events: &mut [EpollEvent], timeout_ms: i32, mask: Option<&SigSet>) -> KResult<usize> {
        self.sys_epoll_pwait(ep, events, timeout_ms, mask)
    }
    fn epoll_pwait2(
        &self,
        ep: Fd,
        events: &mut [EpollEvent],
        timeout: Option<&Timespec>,
        mask: Option<&SigSet>,
    ) -> KResult<usize> {
        self.sys_epoll_pwait2(ep, events, timeout, mask)
    }
    fn eventfd2(&self, initval: u32, flags: u32) -> KResult<Fd> { self.sys_eventfd2(initval, flags) }
    fn inotify_init1(&self, flags: u32) -> KResult<Fd> { self.sys_inotify_init1(flags) }
    fn inotify_add_watch(&self, fd: Fd, path: KStr<'_>, mask: u32) -> KResult<i32> {
        self.sys_inotify_add_watch(fd, path, mask)
    }
    fn inotify_rm_watch(&self, fd: Fd, wd: i32) -> KResult<()> { self.sys_inotify_rm_watch(fd, wd) }
    fn fanotify_init(&self, flags: u32, event_flags: u32) -> KResult<Fd> { self.sys_fanotify_init(flags, event_flags) }
    fn fanotify_mark(&self, fd: Fd, flags: u32, mask: u64, dir: Fd, path: Option<KStr<'_>>) -> KResult<()> {
        self.sys_fanotify_mark(fd, flags, mask, dir, path)
    }

    // ------------------------------------------------------------ durability, space
    fn fsync(&self, fd: Fd) -> KResult<()> { self.sys_fsync(fd) }
    fn fdatasync(&self, fd: Fd) -> KResult<()> { self.sys_fdatasync(fd) }
    fn syncfs(&self, fd: Fd) -> KResult<()> { self.sys_syncfs(fd) }
    fn sync_file_range(&self, fd: Fd, offset: i64, len: i64, flags: u32) -> KResult<()> {
        self.sys_sync_file_range(fd, offset, len, flags)
    }
    fn fadvise(&self, fd: Fd, offset: i64, len: i64, advice: u32) -> KResult<()> {
        self.sys_fadvise(fd, offset, len, advice)
    }
    fn fallocate(&self, fd: Fd, mode: u32, offset: i64, len: i64) -> KResult<()> {
        self.sys_fallocate(fd, mode, offset, len)
    }
    fn ftruncate(&self, fd: Fd, len: i64) -> KResult<()> { self.sys_ftruncate(fd, len) }
    fn truncate(&self, path: KStr<'_>, len: i64) -> KResult<()> { self.sys_truncate(path, len) }
    fn flock(&self, fd: Fd, op: u32) -> KResult<()> { self.sys_flock(fd, op) }

    // ------------------------------------------------------------ namespace and metadata
    fn fstatat(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Stat> { self.sys_fstatat(dir, path, flags) }
    fn fstatat_into(&self, dir: Fd, path: KStr<'_>, flags: u32, dst: &mut Stat) -> KResult<()> {
        self.sys_fstatat_into(dir, path, flags, dst)
    }
    fn fstat(&self, fd: Fd) -> KResult<Stat> { self.sys_fstat(fd) }
    fn statx(&self, dir: Fd, path: KStr<'_>, flags: u32, mask: u32) -> KResult<Statx> {
        self.sys_statx(dir, path, flags, mask)
    }
    fn statfs(&self, path: KStr<'_>) -> KResult<Statfs> { self.sys_statfs(path) }
    fn fstatfs(&self, fd: Fd) -> KResult<Statfs> { self.sys_fstatfs(fd) }
    fn getdents64(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> { self.sys_getdents64(fd, buf) }
    fn getcwd(&self, buf: &mut [u8]) -> KResult<usize> { self.sys_getcwd(buf) }
    fn chdir(&self, path: KStr<'_>) -> KResult<()> { self.sys_chdir(path) }
    fn fchdir(&self, fd: Fd) -> KResult<()> { self.sys_fchdir(fd) }
    fn chroot(&self, path: KStr<'_>) -> KResult<()> { self.sys_chroot(path) }
    fn mkdirat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> { self.sys_mkdirat(dir, path, mode) }
    fn mknodat(&self, dir: Fd, path: KStr<'_>, mode: u32, dev: u32) -> KResult<()> {
        self.sys_mknodat(dir, path, mode, dev)
    }
    fn linkat(&self, old_dir: Fd, old: KStr<'_>, new_dir: Fd, new: KStr<'_>, flags: u32) -> KResult<()> {
        self.sys_linkat(old_dir, old, new_dir, new, flags)
    }
    fn symlinkat(&self, target: KStr<'_>, dir: Fd, path: KStr<'_>) -> KResult<()> {
        self.sys_symlinkat(target, dir, path)
    }
    fn readlinkat(&self, dir: Fd, path: KStr<'_>, buf: &mut [u8]) -> KResult<usize> {
        self.sys_readlinkat(dir, path, buf)
    }
    fn unlinkat(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<()> { self.sys_unlinkat(dir, path, flags) }
    fn renameat2(&self, old_dir: Fd, old: KStr<'_>, new_dir: Fd, new: KStr<'_>, flags: u32) -> KResult<()> {
        self.sys_renameat2(old_dir, old, new_dir, new, flags)
    }
    fn fchmodat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> { self.sys_fchmodat(dir, path, mode) }
    fn fchmodat2(&self, dir: Fd, path: KStr<'_>, mode: u32, flags: u32) -> KResult<()> {
        self.sys_fchmodat2(dir, path, mode, flags)
    }
    fn fchmod(&self, fd: Fd, mode: u32) -> KResult<()> { self.sys_fchmod(fd, mode) }
    fn fchownat(&self, dir: Fd, path: KStr<'_>, uid: u32, gid: u32, flags: u32) -> KResult<()> {
        self.sys_fchownat(dir, path, uid, gid, flags)
    }
    fn fchown(&self, fd: Fd, uid: u32, gid: u32) -> KResult<()> { self.sys_fchown(fd, uid, gid) }
    fn faccessat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> { self.sys_faccessat(dir, path, mode) }
    fn faccessat2(&self, dir: Fd, path: KStr<'_>, mode: u32, flags: u32) -> KResult<()> {
        self.sys_faccessat2(dir, path, mode, flags)
    }
    fn utimensat(&self, dir: Fd, path: Option<KStr<'_>>, times: Option<&[Timespec; 2]>, flags: u32) -> KResult<()> {
        self.sys_utimensat(dir, path, times, flags)
    }
    fn setxattr(&self, path: KStr<'_>, nofollow: bool, name: KStr<'_>, value: &[u8], flags: u32) -> KResult<()> {
        self.sys_setxattr(path, nofollow, name, value, flags)
    }
    fn fsetxattr(&self, fd: Fd, name: KStr<'_>, value: &[u8], flags: u32) -> KResult<()> {
        self.sys_fsetxattr(fd, name, value, flags)
    }
    fn getxattr(&self, path: KStr<'_>, nofollow: bool, name: KStr<'_>, buf: &mut [u8]) -> KResult<usize> {
        self.sys_getxattr(path, nofollow, name, buf)
    }
    fn fgetxattr(&self, fd: Fd, name: KStr<'_>, buf: &mut [u8]) -> KResult<usize> { self.sys_fgetxattr(fd, name, buf) }
    fn listxattr(&self, path: KStr<'_>, nofollow: bool, buf: &mut [u8]) -> KResult<usize> {
        self.sys_listxattr(path, nofollow, buf)
    }
    fn flistxattr(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> { self.sys_flistxattr(fd, buf) }
    fn removexattr(&self, path: KStr<'_>, nofollow: bool, name: KStr<'_>) -> KResult<()> {
        self.sys_removexattr(path, nofollow, name)
    }
    fn fremovexattr(&self, fd: Fd, name: KStr<'_>) -> KResult<()> { self.sys_fremovexattr(fd, name) }

    // ------------------------------------------------------------ mounting
    fn mount(
        &self,
        source: Option<KStr<'_>>,
        target: KStr<'_>,
        fstype: Option<KStr<'_>>,
        flags: u64,
        data: Option<KStr<'_>>,
    ) -> KResult<()> {
        self.sys_mount(source, target, fstype, flags, data)
    }
    fn umount2(&self, target: KStr<'_>, flags: u32) -> KResult<()> { self.sys_umount2(target, flags) }
    fn pivot_root(&self, new_root: KStr<'_>, put_old: KStr<'_>) -> KResult<()> {
        self.sys_pivot_root(new_root, put_old)
    }
    fn fsopen(&self, fstype: KStr<'_>, flags: u32) -> KResult<Fd> { self.sys_fsopen(fstype, flags) }
    fn fsconfig(&self, fd: Fd, cmd: FsconfigCmd, key: Option<KStr<'_>>, value: FsValue<'_>, aux: i32) -> KResult<()> {
        self.sys_fsconfig(fd, cmd, key, value, aux)
    }
    fn fsmount(&self, fd: Fd, flags: u32, attrs: u32) -> KResult<Fd> { self.sys_fsmount(fd, flags, attrs) }
    fn fspick(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Fd> { self.sys_fspick(dir, path, flags) }
    fn move_mount(&self, from_dir: Fd, from: KStr<'_>, to_dir: Fd, to: KStr<'_>, flags: u32) -> KResult<()> {
        self.sys_move_mount(from_dir, from, to_dir, to, flags)
    }
    fn open_tree(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Fd> { self.sys_open_tree(dir, path, flags) }
    fn mount_setattr(&self, dir: Fd, path: KStr<'_>, flags: u32, attr: &MountAttr) -> KResult<()> {
        self.sys_mount_setattr(dir, path, flags, attr)
    }
    fn swapon(&self, path: KStr<'_>, flags: u32) -> KResult<()> { self.sys_swapon(path, flags) }
    fn swapoff(&self, path: KStr<'_>) -> KResult<()> { self.sys_swapoff(path) }
    fn quotactl(&self, cmd: QuotaCmd, qtype: u32, special: Option<KStr<'_>>, id: i32, buf: &mut [u8]) -> KResult<()> {
        self.sys_quotactl(cmd, qtype, special, id, buf)
    }
    fn statmount(&self, req: &MntIdReq, buf: &mut [u8], flags: u32) -> KResult<()> {
        self.sys_statmount(req, buf, flags)
    }
    fn listmount(&self, req: &MntIdReq, ids: &mut [u64], flags: u32) -> KResult<usize> {
        self.sys_listmount(req, ids, flags)
    }
    fn quotactl_on(&self, qtype: u32, special: KStr<'_>, format: i32, quota_file: KStr<'_>) -> KResult<()> {
        self.sys_quotactl_on(qtype, special, format, quota_file)
    }

    // ------------------------------------------------------------ sockets
    fn socket(&self, domain: u32, stype: u32, protocol: u32) -> KResult<Fd> { self.sys_socket(domain, stype, protocol) }
    fn socketpair(&self, domain: u32, stype: u32, protocol: u32) -> KResult<[Fd; 2]> {
        self.sys_socketpair(domain, stype, protocol)
    }
    fn bind(&self, fd: Fd, addr: &[u8]) -> KResult<()> { self.sys_bind(fd, addr) }
    fn listen(&self, fd: Fd, backlog: i32) -> KResult<()> { self.sys_listen(fd, backlog) }
    fn accept(&self, fd: Fd, peer: Option<&mut SockAddrBuf>) -> KResult<Fd> { self.sys_accept(fd, peer) }
    fn accept4(&self, fd: Fd, peer: Option<&mut SockAddrBuf>, flags: u32) -> KResult<Fd> {
        self.sys_accept4(fd, peer, flags)
    }
    fn connect(&self, fd: Fd, addr: &[u8]) -> KResult<()> { self.sys_connect(fd, addr) }
    fn shutdown(&self, fd: Fd, how: u32) -> KResult<()> { self.sys_shutdown(fd, how) }
    fn getsockname(&self, fd: Fd, addr: &mut SockAddrBuf) -> KResult<()> { self.sys_getsockname(fd, addr) }
    fn getpeername(&self, fd: Fd, addr: &mut SockAddrBuf) -> KResult<()> { self.sys_getpeername(fd, addr) }
    fn getsockopt(&self, fd: Fd, level: u32, name: u32, value: &mut [u8]) -> KResult<usize> {
        self.sys_getsockopt(fd, level, name, value)
    }
    fn setsockopt(&self, fd: Fd, level: SockLevel, name: u32, value: &[u8]) -> KResult<()> {
        self.sys_setsockopt(fd, level, name, value)
    }
    fn sendto(&self, fd: Fd, buf: &[u8], flags: u32, addr: Option<&[u8]>) -> KResult<usize> {
        self.sys_sendto(fd, buf, flags, addr)
    }
    fn recvfrom(&self, fd: Fd, buf: &mut [u8], flags: u32, from: Option<&mut SockAddrBuf>) -> KResult<usize> {
        self.sys_recvfrom(fd, buf, flags, from)
    }
    fn sendmsg(&self, fd: Fd, msg: &MsgHdr<'_>, flags: u32) -> KResult<usize> { self.sys_sendmsg(fd, msg, flags) }
    fn recvmsg(&self, fd: Fd, msg: &mut MsgHdrMut<'_>, flags: u32) -> KResult<usize> {
        self.sys_recvmsg(fd, msg, flags)
    }
    fn sendmmsg(&self, fd: Fd, msgs: &mut [MMsgHdr<'_>], flags: u32) -> KResult<usize> {
        self.sys_sendmmsg(fd, msgs, flags)
    }
    fn recvmmsg(
        &self,
        fd: Fd,
        msgs: &mut [MMsgHdrMut<'_>],
        flags: u32,
        timeout: Option<&mut Timespec>,
    ) -> KResult<usize> {
        self.sys_recvmmsg(fd, msgs, flags, timeout)
    }

    // ------------------------------------------------------------ time
    fn clock_gettime(&self, clock: i32) -> KResult<Timespec> { self.sys_clock_gettime(clock) }
    fn clock_getres(&self, clock: i32) -> KResult<Timespec> { self.sys_clock_getres(clock) }
    fn clock_settime(&self, clock: i32, ts: &Timespec) -> KResult<()> { self.sys_clock_settime(clock, ts) }
    fn clock_adjtime(&self, clock: i32, tx: &mut Timex) -> KResult<i32> { self.sys_clock_adjtime(clock, tx) }
    fn clock_nanosleep(&self, clock: i32, flags: u32, req: &Timespec, rem: Option<&mut Timespec>) -> KResult<()> {
        self.sys_clock_nanosleep(clock, flags, req, rem)
    }
    fn gettimeofday(&self) -> KResult<(Timeval, Timezone)> { self.sys_gettimeofday() }
    fn settimeofday(&self, tv: Option<&Timeval>, tz: Option<&Timezone>) -> KResult<()> { self.sys_settimeofday(tv, tz) }
    fn time(&self) -> KResult<i64> { self.sys_time() }
    fn times(&self, buf: &mut Tms) -> KResult<u64> { self.sys_times(buf) }
    fn setitimer(&self, which: u32, new: &Itimerval) -> KResult<Itimerval> { self.sys_setitimer(which, new) }
    fn getitimer(&self, which: u32) -> KResult<Itimerval> { self.sys_getitimer(which) }
    fn alarm(&self, seconds: u32) -> KResult<u32> { self.sys_alarm(seconds) }
    fn timer_create(&self, clock: i32, event: Option<&SigEvent>) -> KResult<i32> { self.sys_timer_create(clock, event) }
    fn timer_settime(&self, id: i32, flags: u32, new: &Itimerspec) -> KResult<Itimerspec> {
        self.sys_timer_settime(id, flags, new)
    }
    fn timer_gettime(&self, id: i32) -> KResult<Itimerspec> { self.sys_timer_gettime(id) }
    fn timer_getoverrun(&self, id: i32) -> KResult<i32> { self.sys_timer_getoverrun(id) }
    fn timer_delete(&self, id: i32) -> KResult<()> { self.sys_timer_delete(id) }
    fn timerfd_create(&self, clock: i32, flags: u32) -> KResult<Fd> { self.sys_timerfd_create(clock, flags) }
    fn timerfd_settime(&self, fd: Fd, flags: u32, new: &Itimerspec) -> KResult<Itimerspec> {
        self.sys_timerfd_settime(fd, flags, new)
    }
    fn timerfd_gettime(&self, fd: Fd) -> KResult<Itimerspec> { self.sys_timerfd_gettime(fd) }

    // ------------------------------------------------------------ scheduling, resources
    fn sched_setscheduler(&self, pid: i32, policy: u32, param: &SchedParam) -> KResult<()> {
        self.sys_sched_setscheduler(pid, policy, param)
    }
    fn sched_getscheduler(&self, pid: i32) -> KResult<u32> { self.sys_sched_getscheduler(pid) }
    fn sched_setparam(&self, pid: i32, param: &SchedParam) -> KResult<()> { self.sys_sched_setparam(pid, param) }
    fn sched_getparam(&self, pid: i32) -> KResult<SchedParam> { self.sys_sched_getparam(pid) }
    fn sched_get_priority_min(&self, policy: u32) -> KResult<i32> { self.sys_sched_get_priority_min(policy) }
    fn sched_get_priority_max(&self, policy: u32) -> KResult<i32> { self.sys_sched_get_priority_max(policy) }
    fn sched_rr_get_interval(&self, pid: i32) -> KResult<Timespec> { self.sys_sched_rr_get_interval(pid) }
    fn sched_setaffinity(&self, pid: i32, mask: &[u8]) -> KResult<()> { self.sys_sched_setaffinity(pid, mask) }
    fn sched_getaffinity(&self, pid: i32, mask: &mut [u8]) -> KResult<usize> { self.sys_sched_getaffinity(pid, mask) }
    fn getcpu(&self) -> KResult<(u32, u32)> { self.sys_getcpu() }
    fn getpriority(&self, which: u32, who: u32) -> KResult<i32> { self.sys_getpriority(which, who) }
    fn setpriority(&self, which: u32, who: u32, prio: i32) -> KResult<()> { self.sys_setpriority(which, who, prio) }
    fn prlimit(&self, pid: i32, resource: u32, new: Option<&Rlimit>) -> KResult<Rlimit> {
        self.sys_prlimit(pid, resource, new)
    }
    fn getrusage(&self, who: i32) -> KResult<Rusage> { self.sys_getrusage(who) }
    fn sysinfo(&self) -> KResult<Sysinfo> { self.sys_sysinfo() }
    fn sched_setattr(&self, pid: i32, attr: &SchedAttr, flags: u32) -> KResult<()> {
        self.sys_sched_setattr(pid, attr, flags)
    }
    fn sched_getattr(&self, pid: i32, flags: u32) -> KResult<SchedAttr> { self.sys_sched_getattr(pid, flags) }

    // ------------------------------------------------------------ IPC
    fn msgget(&self, key: i32, flags: u32) -> KResult<i32> { self.sys_msgget(key, flags) }
    fn msgsnd(&self, id: i32, msg: &[u8], flags: u32) -> KResult<()> { self.sys_msgsnd(id, msg, flags) }
    fn msgrcv(&self, id: i32, buf: &mut [u8], mtype: i64, flags: u32) -> KResult<usize> {
        self.sys_msgrcv(id, buf, mtype, flags)
    }
    fn msgctl(&self, id: i32, cmd: MsgCtl, buf: &mut MsqidDs) -> KResult<i32> { self.sys_msgctl(id, cmd, buf) }
    fn semget(&self, key: i32, nsems: i32, flags: u32) -> KResult<i32> { self.sys_semget(key, nsems, flags) }
    fn semtimedop(&self, id: i32, ops: &[Sembuf], timeout: Option<&Timespec>) -> KResult<()> {
        self.sys_semtimedop(id, ops, timeout)
    }
    fn semctl_int(&self, id: i32, num: i32, cmd: SemCtlInt, value: i32) -> KResult<i32> {
        self.sys_semctl_int(id, num, cmd, value)
    }
    fn semctl_ds(&self, id: i32, cmd: SemCtlDs, buf: &mut SemidDs) -> KResult<i32> { self.sys_semctl_ds(id, cmd, buf) }
    fn semctl_getall(&self, id: i32, values: &mut [u16]) -> KResult<()> { self.sys_semctl_getall(id, values) }
    fn semctl_setall(&self, id: i32, values: &[u16]) -> KResult<()> { self.sys_semctl_setall(id, values) }
    fn shmget(&self, key: i32, size_: usize, flags: u32) -> KResult<i32> { self.sys_shmget(key, size_, flags) }
    fn shmat(&self, id: i32, flags: u32) -> KResult<Region> { self.sys_shmat(id, flags) }
    fn shmdt(&self, region: Region) -> KResult<()> { self.sys_shmdt(region) }
    fn shmctl(&self, id: i32, cmd: ShmCtl, buf: &mut ShmidDs) -> KResult<i32> { self.sys_shmctl(id, cmd, buf) }
    fn mq_open(&self, name: KStr<'_>, flags: u32, mode: u32, attr: Option<&MqAttr>) -> KResult<Fd> {
        self.sys_mq_open(name, flags, mode, attr)
    }
    fn mq_unlink(&self, name: KStr<'_>) -> KResult<()> { self.sys_mq_unlink(name) }
    fn mq_timedsend(&self, fd: Fd, msg: &[u8], prio: u32, timeout: Option<&Timespec>) -> KResult<()> {
        self.sys_mq_timedsend(fd, msg, prio, timeout)
    }
    fn mq_timedreceive(
        &self,
        fd: Fd,
        buf: &mut [u8],
        prio: Option<&mut u32>,
        timeout: Option<&Timespec>,
    ) -> KResult<usize> {
        self.sys_mq_timedreceive(fd, buf, prio, timeout)
    }
    fn mq_notify(&self, fd: Fd, event: Option<&SigEvent>) -> KResult<()> { self.sys_mq_notify(fd, event) }
    fn mq_getsetattr(&self, fd: Fd, new: Option<&MqAttr>) -> KResult<MqAttr> { self.sys_mq_getsetattr(fd, new) }

    // ------------------------------------------------------------ randomness
    fn getrandom(&self, buf: &mut [u8], flags: u32) -> KResult<usize> { self.sys_getrandom(buf, flags) }

    // ------------------------------------------------------------ system
    fn uname(&self) -> KResult<Utsname> { self.sys_uname() }
    fn sethostname(&self, name: &[u8]) -> KResult<()> { self.sys_sethostname(name) }
    fn setdomainname(&self, name: &[u8]) -> KResult<()> { self.sys_setdomainname(name) }
    fn reboot(&self, magic1: u32, magic2: u32, cmd: u32, arg: Option<KStr<'_>>) -> KResult<()> {
        self.sys_reboot(magic1, magic2, cmd, arg)
    }
    fn syslog(&self, action: i32, buf: &mut [u8]) -> KResult<usize> { self.sys_syslog(action, buf) }
    fn acct(&self, path: Option<KStr<'_>>) -> KResult<()> { self.sys_acct(path) }
    fn ioperm(&self, from: u64, num: u64, on: bool) -> KResult<()> { self.sys_ioperm(from, num, on) }
    fn iopl(&self, level: u32) -> KResult<()> { self.sys_iopl(level) }
    fn modify_ldt_read(&self, func: u32, buf: &mut [u8]) -> KResult<usize> { self.sys_modify_ldt_read(func, buf) }
    fn init_module(&self, image: &[u8], params: KStr<'_>) -> KResult<()> { self.sys_init_module(image, params) }
    fn finit_module(&self, fd: Fd, params: KStr<'_>, flags: u32) -> KResult<()> {
        self.sys_finit_module(fd, params, flags)
    }
    fn delete_module(&self, name: KStr<'_>, flags: u32) -> KResult<()> { self.sys_delete_module(name, flags) }
    fn vhangup(&self) -> KResult<()> { self.sys_vhangup() }
    fn personality(&self, persona: u32) -> KResult<u32> { self.sys_personality(persona) }
    fn prctl_int(&self, opt: PrctlInt, a2: u64, a3: u64) -> KResult<i64> { self.sys_prctl_int(opt, a2, a3) }
    fn prctl_get_int(&self, opt: PrctlIntOut) -> KResult<i32> { self.sys_prctl_get_int(opt) }
    fn prctl_set_name(&self, name: &[u8; 16]) -> KResult<()> { self.sys_prctl_set_name(name) }
    fn prctl_get_name(&self) -> KResult<[u8; 16]> { self.sys_prctl_get_name() }
    fn unshare(&self, flags: u64) -> KResult<()> { self.sys_unshare(flags) }
    fn setns(&self, fd: Fd, nstype: u32) -> KResult<()> { self.sys_setns(fd, nstype) }
    fn ptrace(&self, op: PtraceOp, pid: i32, addr: u64, data: u64) -> KResult<i64> {
        self.sys_ptrace(op, pid, addr, data)
    }
    fn ptrace_peek(&self, op: PtracePeek, pid: i32, addr: u64) -> KResult<u64> { self.sys_ptrace_peek(op, pid, addr) }

    // ------------------------------------------------------------ infallible
    fn getpid(&self) -> i32 { self.sys_getpid() }
    fn getppid(&self) -> i32 { self.sys_getppid() }
    fn gettid(&self) -> i32 { self.sys_gettid() }
    fn getuid(&self) -> u32 { self.sys_getuid() }
    fn geteuid(&self) -> u32 { self.sys_geteuid() }
    fn getgid(&self) -> u32 { self.sys_getgid() }
    fn getegid(&self) -> u32 { self.sys_getegid() }
    fn setfsuid(&self, uid: u32) -> u32 { self.sys_setfsuid(uid) }
    fn setfsgid(&self, gid: u32) -> u32 { self.sys_setfsgid(gid) }
    fn getpgrp(&self) -> i32 { self.sys_getpgrp() }
    fn sched_yield(&self) { self.sys_sched_yield() }
    fn sync(&self) { self.sys_sync() }
    fn umask(&self, mask: u32) -> u32 { self.sys_umask(mask) }
    fn exit_group(&self, status: i32) -> ! { self.sys_exit_group(status) }
    fn region_bytes<'a>(&self, region: &'a mut Region) -> Option<&'a mut [u8]> { self.sys_region_bytes(region) }
    fn region_words<'a>(&self, region: &'a Region) -> Option<&'a [AtomicU32]> { self.sys_region_words(region) }
}
