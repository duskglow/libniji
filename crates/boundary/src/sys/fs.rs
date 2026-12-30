//! `Sys` implementation helpers for descriptors, I/O, events, filesystem metadata, paths, and mounts.

use super::*;

impl<const CP: bool> CSysImpl<CP> {
    // ------------------------------------------------------------ descriptors
    #[inline(always)]
    pub(super) fn sys_openat(&self, dir: Fd, path: KStr<'_>, flags: u32, mode: u32) -> KResult<Fd> {
        fdr(sc!(nr::OPENAT; f(dir), s(path), u(flags), u(mode)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_openat2(&self, dir: Fd, path: KStr<'_>, how: &OpenHow) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `openat2(2)`.
            unsafe { niji_sys_openat2(f(dir), s(path), c(how), z(size_of::<OpenHow>())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_open_by_handle_at(&self, mount_fd: Fd, handle: &FileHandle, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `open_by_handle_at(2)`.
            unsafe { niji_sys_open_by_handle_at(f(mount_fd), c(handle), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_name_to_handle_at(
        &self,
        dir: Fd,
        path: KStr<'_>,
        handle: &mut FileHandle,
        flags: u32,
    ) -> KResult<i32> {
        let mut mount_id = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `name_to_handle_at(2)`.
            unsafe { niji_sys_name_to_handle_at(f(dir), s(path), m(handle), m(&mut mount_id), u(flags)) }).map(|()| mount_id)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_close(&self, fd: Fd) -> KResult<()> {
        // A cancellation point whose descriptor is closed regardless (§22.3, ⚑ KERN): the call
        // is made outside the window, then a due request is acted on.
        let r =
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `close(2)`.
            unsafe { niji_sys_close(f(fd)) };
        if CP {
            crate::thread::with_current_desc(|d| {
                if niji_rt::thread::cancel_due(d.cancel.load(core::sync::atomic::Ordering::Acquire)) {
                    d.cancel.fetch_or(niji_rt::thread::CANCEL_HIT, core::sync::atomic::Ordering::AcqRel);
                }
            });
        }
        unit(r)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_close_range(&self, first: u32, last: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `close_range(2)`.
            unsafe { niji_sys_close_range(u(first), u(last), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_dup(&self, fd: Fd) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `dup(2)`.
            unsafe { niji_sys_dup(f(fd)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_dup2(&self, old: Fd, new: Fd) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `dup2(2)`.
            unsafe { niji_sys_dup2(f(old), f(new)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_dup3(&self, old: Fd, new: Fd, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `dup3(2)`.
            unsafe { niji_sys_dup3(f(old), f(new), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fcntl_int(&self, fd: Fd, cmd: FcntlInt, arg: i64) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd.code()), arg) }).map(|v| v as i64)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fcntl_lock(&self, fd: Fd, cmd: FcntlLock, lock: &mut Flock) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd.code()), xm(lock)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fcntl_owner_ex(&self, fd: Fd, set: bool, owner: &mut FOwnerEx) -> KResult<()> {
        let cmd = if set { F_SETOWN_EX } else { F_GETOWN_EX };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd), xm(owner)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fcntl_hint(&self, fd: Fd, cmd: FcntlHint, hint: &mut u64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fcntl(2)`.
            unsafe { niji_sys_fcntl(f(fd), u(cmd.code()), xm(hint)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_ioctl_none(&self, fd: Fd, req: IoctlNone) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(req.code()), 0) }).map(|v| v as i64)
    }
    #[inline(always)]
    pub(super) fn sys_ioctl_int(&self, fd: Fd, req: IoctlIntArg, arg: i64) -> KResult<i64> {
        // `TCSBRK` waits for output to drain: a cancellation point in the `CP` kernel
        // (`tcdrain`, §19.1).
        r(sc!(nr::IOCTL; f(fd), u(req.code()), arg)).map(|v| v as i64)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_ioctl_get_int(&self, fd: Fd, req: IoctlIntOut) -> KResult<i32> {
        let mut v = 0i32;
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(req.code()), xm(&mut v)) }).map(|()| v)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_ioctl_set_int(&self, fd: Fd, req: IoctlIntIn, value: i32) -> KResult<i64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(req.code()), xc(&value)) }).map(|v| v as i64)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tcgets(&self, fd: Fd) -> KResult<KTermios> {
        let mut t = KTermios::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(TCGETS), xm(&mut t)) }).map(|()| t)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tcsets(&self, fd: Fd, when: TcSet, t: &KTermios) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(when.code()), xc(t)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tcgets2(&self, fd: Fd) -> KResult<KTermios2> {
        let mut t = KTermios2::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(TCGETS2), xm(&mut t)) }).map(|()| t)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tcsets2(&self, fd: Fd, when: TcSet2, t: &KTermios2) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(when.code()), xc(t)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tiocgwinsz(&self, fd: Fd) -> KResult<Winsize> {
        let mut w = Winsize::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(TIOCGWINSZ), xm(&mut w)) }).map(|()| w)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tiocswinsz(&self, fd: Fd, ws: &Winsize) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), 0x5414, xc(ws)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fsverity_enable(&self, fd: Fd, hash_alg: u32, block_size: u32) -> KResult<()> {
        let arg =
            FsverityEnableArg { version: 1, hash_algorithm: hash_alg, block_size, ..FsverityEnableArg::default() };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ioctl(2)`.
            unsafe { niji_sys_ioctl(f(fd), u(FS_IOC_ENABLE_VERITY), xc(&arg)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pipe2(&self, flags: u32) -> KResult<[Fd; 2]> {
        let mut p = [0i32; 2];
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pipe2(2)`.
            unsafe { niji_sys_pipe2(m(&mut p), u(flags)) }).map(|()| p.map(Fd::new))
    }

    // ------------------------------------------------------------ data transfer
    #[inline(always)]
    pub(super) fn sys_read(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> {
        size(sc!(nr::READ; f(fd), bm(buf), z(buf.len())))
    }
    #[inline(always)]
    pub(super) fn sys_write(&self, fd: Fd, buf: &[u8]) -> KResult<usize> {
        size(sc!(nr::WRITE; f(fd), b(buf), z(buf.len())))
    }
    #[inline(always)]
    pub(super) fn sys_pread(&self, fd: Fd, buf: &mut [u8], offset: i64) -> KResult<usize> {
        size(sc!(nr::PREAD64; f(fd), bm(buf), z(buf.len()), offset))
    }
    #[inline(always)]
    pub(super) fn sys_pwrite(&self, fd: Fd, buf: &[u8], offset: i64) -> KResult<usize> {
        size(sc!(nr::PWRITE64; f(fd), b(buf), z(buf.len()), offset))
    }
    #[inline(always)]
    pub(super) fn sys_readv(&self, fd: Fd, iov: &mut [IoVecMut<'_>]) -> KResult<usize> {
        size(sc!(nr::READV; f(fd), iov.as_ptr().cast(), z(iov.len())))
    }
    #[inline(always)]
    pub(super) fn sys_writev(&self, fd: Fd, iov: &[IoVec<'_>]) -> KResult<usize> {
        size(sc!(nr::WRITEV; f(fd), iov.as_ptr().cast(), z(iov.len())))
    }
    #[inline(always)]
    pub(super) fn sys_preadv(&self, fd: Fd, iov: &mut [IoVecMut<'_>], offset: i64) -> KResult<usize> {
        size(sc!(nr::PREADV; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0))
    }
    #[inline(always)]
    pub(super) fn sys_pwritev(&self, fd: Fd, iov: &[IoVec<'_>], offset: i64) -> KResult<usize> {
        size(sc!(nr::PWRITEV; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0))
    }
    #[inline(always)]
    pub(super) fn sys_preadv2(&self, fd: Fd, iov: &mut [IoVecMut<'_>], offset: i64, flags: u32) -> KResult<usize> {
        size(sc!(nr::PREADV2; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0, u(flags)))
    }
    #[inline(always)]
    pub(super) fn sys_pwritev2(&self, fd: Fd, iov: &[IoVec<'_>], offset: i64, flags: u32) -> KResult<usize> {
        size(sc!(nr::PWRITEV2; f(fd), iov.as_ptr().cast(), z(iov.len()), offset, 0, u(flags)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_lseek(&self, fd: Fd, offset: i64, whence: u32) -> KResult<u64> {
        r(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lseek(2)`.
            unsafe { niji_sys_lseek(f(fd), offset, u(whence)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sendfile(&self, out: Fd, input: Fd, offset: Option<&mut i64>, count: usize) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sendfile(2)`.
            unsafe { niji_sys_sendfile(f(out), f(input), om(offset), z(count)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_copy_file_range(
        &self,
        input: Fd,
        in_off: Option<&mut i64>,
        out: Fd,
        out_off: Option<&mut i64>,
        len: usize,
        flags: u32,
    ) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `copy_file_range(2)`.
            unsafe { niji_sys_copy_file_range(f(input), om(in_off), f(out), om(out_off), z(len), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_splice(
        &self,
        input: Fd,
        in_off: Option<&mut i64>,
        out: Fd,
        out_off: Option<&mut i64>,
        len: usize,
        flags: u32,
    ) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `splice(2)`.
            unsafe { niji_sys_splice(f(input), om(in_off), f(out), om(out_off), z(len), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_tee(&self, input: Fd, out: Fd, len: usize, flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `tee(2)`.
            unsafe { niji_sys_tee(f(input), f(out), z(len), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_vmsplice(&self, fd: Fd, iov: &mut [IoVecMut<'_>], flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `vmsplice(2)`.
            unsafe { niji_sys_vmsplice(f(fd), iov.as_ptr().cast(), z(iov.len()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_readahead(&self, fd: Fd, offset: i64, count: usize) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `readahead(2)`.
            unsafe { niji_sys_readahead(f(fd), offset, z(count)) })
    }

    // ------------------------------------------------------------ readiness, events
    #[inline(always)]
    pub(super) fn sys_pselect6(
        &self,
        nfds: u32,
        read: Option<&mut FdSet>,
        write: Option<&mut FdSet>,
        except: Option<&mut FdSet>,
        timeout: Option<&mut Timespec>,
        mask: Option<&SigSet>,
    ) -> KResult<usize> {
        if nfds > 1024 {
            return Err(Errno::EINVAL);
        }
        let sig = mask.map(|mk| [ptr::from_ref(mk).expose_provenance(), 8usize]);
        size(sc!(nr::PSELECT6; u(nfds), om(read), om(write), om(except), om(timeout), oc(sig.as_ref())))
    }
    #[inline(always)]
    pub(super) fn sys_ppoll(
        &self,
        fds: &mut [PollFd],
        timeout: Option<&mut Timespec>,
        mask: Option<&SigSet>,
    ) -> KResult<usize> {
        size(sc!(nr::PPOLL; fds.as_mut_ptr().cast(), z(fds.len()), om(timeout), oc(mask), SIGSET_SIZE))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_epoll_create1(&self, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `epoll_create1(2)`.
            unsafe { niji_sys_epoll_create1(u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_epoll_ctl(&self, ep: Fd, op: u32, fd: Fd, event: Option<&EpollEvent>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `epoll_ctl(2)`.
            unsafe { niji_sys_epoll_ctl(f(ep), u(op), f(fd), oc(event)) })
    }
    #[inline(always)]
    pub(super) fn sys_epoll_pwait(
        &self,
        ep: Fd,
        events: &mut [EpollEvent],
        timeout_ms: i32,
        mask: Option<&SigSet>,
    ) -> KResult<usize> {
        let n = i32::try_from(events.len()).unwrap_or(i32::MAX);
        size(sc!(nr::EPOLL_PWAIT; f(ep), events.as_mut_ptr().cast(), i64::from(n), i64::from(timeout_ms), oc(mask), SIGSET_SIZE))
    }
    #[inline(always)]
    pub(super) fn sys_epoll_pwait2(
        &self,
        ep: Fd,
        events: &mut [EpollEvent],
        timeout: Option<&Timespec>,
        mask: Option<&SigSet>,
    ) -> KResult<usize> {
        let n = i32::try_from(events.len()).unwrap_or(i32::MAX);
        size(sc!(nr::EPOLL_PWAIT2; f(ep), events.as_mut_ptr().cast(), i64::from(n), oc(timeout), oc(mask), SIGSET_SIZE))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_eventfd2(&self, initval: u32, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `eventfd2(2)`.
            unsafe { niji_sys_eventfd2(u(initval), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_inotify_init1(&self, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `inotify_init1(2)`.
            unsafe { niji_sys_inotify_init1(u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_inotify_add_watch(&self, fd: Fd, path: KStr<'_>, mask: u32) -> KResult<i32> {
        int(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `inotify_add_watch(2)`.
            unsafe { niji_sys_inotify_add_watch(f(fd), s(path), u(mask)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_inotify_rm_watch(&self, fd: Fd, wd: i32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `inotify_rm_watch(2)`.
            unsafe { niji_sys_inotify_rm_watch(f(fd), i64::from(wd)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fanotify_init(&self, flags: u32, event_flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fanotify_init(2)`.
            unsafe { niji_sys_fanotify_init(u(flags), u(event_flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fanotify_mark(
        &self,
        fd: Fd,
        flags: u32,
        mask: u64,
        dir: Fd,
        path: Option<KStr<'_>>,
    ) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fanotify_mark(2)`.
            unsafe { niji_sys_fanotify_mark(f(fd), u(flags), mask as i64, f(dir), os(path)) })
    }

    // ------------------------------------------------------------ durability, space
    #[inline(always)]
    pub(super) fn sys_fsync(&self, fd: Fd) -> KResult<()> {
        unit(sc!(nr::FSYNC; f(fd)))
    }
    #[inline(always)]
    pub(super) fn sys_fdatasync(&self, fd: Fd) -> KResult<()> {
        unit(sc!(nr::FDATASYNC; f(fd)))
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_syncfs(&self, fd: Fd) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `syncfs(2)`.
            unsafe { niji_sys_syncfs(f(fd)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_sync_file_range(&self, fd: Fd, offset: i64, len: i64, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `sync_file_range(2)`.
            unsafe { niji_sys_sync_file_range(f(fd), offset, len, u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fadvise(&self, fd: Fd, offset: i64, len: i64, advice: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fadvise64(2)`.
            unsafe { niji_sys_fadvise64(f(fd), offset, len, u(advice)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fallocate(&self, fd: Fd, mode: u32, offset: i64, len: i64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fallocate(2)`.
            unsafe { niji_sys_fallocate(f(fd), u(mode), offset, len) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_ftruncate(&self, fd: Fd, len: i64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `ftruncate(2)`.
            unsafe { niji_sys_ftruncate(f(fd), len) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_truncate(&self, path: KStr<'_>, len: i64) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `truncate(2)`.
            unsafe { niji_sys_truncate(s(path), len) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_flock(&self, fd: Fd, op: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `flock(2)`.
            unsafe { niji_sys_flock(f(fd), u(op)) })
    }

    // ------------------------------------------------------------ namespace and metadata
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fstatat(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Stat> {
        let mut st = Stat::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `newfstatat(2)`.
            unsafe { niji_sys_newfstatat(f(dir), s(path), m(&mut st), u(flags)) }).map(|()| st)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fstatat_into(&self, dir: Fd, path: KStr<'_>, flags: u32, dst: &mut Stat) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `newfstatat(2)`.
            unsafe { niji_sys_newfstatat(f(dir), s(path), m(dst), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fstat(&self, fd: Fd) -> KResult<Stat> {
        let mut st = Stat::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fstat(2)`.
            unsafe { niji_sys_fstat(f(fd), m(&mut st)) }).map(|()| st)
    }
    #[inline(always)]
    pub(super) fn sys_statx(&self, dir: Fd, path: KStr<'_>, flags: u32, mask: u32) -> KResult<Statx> {
        let mut st = Statx::default();
        self.statx_into(dir, path, flags, mask, &mut st).map(|()| st)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_statfs(&self, path: KStr<'_>) -> KResult<Statfs> {
        let mut st = Statfs::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `statfs(2)`.
            unsafe { niji_sys_statfs(s(path), m(&mut st)) }).map(|()| st)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fstatfs(&self, fd: Fd) -> KResult<Statfs> {
        let mut st = Statfs::default();
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fstatfs(2)`.
            unsafe { niji_sys_fstatfs(f(fd), m(&mut st)) }).map(|()| st)
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getdents64(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> {
        let n = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getdents64(2)`.
            unsafe { niji_sys_getdents64(f(fd), bm(buf), u(n)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getcwd(&self, buf: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getcwd(2)`.
            unsafe { niji_sys_getcwd(bm(buf), z(buf.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_chdir(&self, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `chdir(2)`.
            unsafe { niji_sys_chdir(s(path)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fchdir(&self, fd: Fd) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchdir(2)`.
            unsafe { niji_sys_fchdir(f(fd)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_chroot(&self, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `chroot(2)`.
            unsafe { niji_sys_chroot(s(path)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mkdirat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mkdirat(2)`.
            unsafe { niji_sys_mkdirat(f(dir), s(path), u(mode)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mknodat(&self, dir: Fd, path: KStr<'_>, mode: u32, dev: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mknodat(2)`.
            unsafe { niji_sys_mknodat(f(dir), s(path), u(mode), u(dev)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_linkat(&self, old_dir: Fd, old: KStr<'_>, new_dir: Fd, new: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `linkat(2)`.
            unsafe { niji_sys_linkat(f(old_dir), s(old), f(new_dir), s(new), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_symlinkat(&self, target: KStr<'_>, dir: Fd, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `symlinkat(2)`.
            unsafe { niji_sys_symlinkat(s(target), f(dir), s(path)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_readlinkat(&self, dir: Fd, path: KStr<'_>, buf: &mut [u8]) -> KResult<usize> {
        let n = i32::try_from(buf.len()).unwrap_or(i32::MAX);
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `readlinkat(2)`.
            unsafe { niji_sys_readlinkat(f(dir), s(path), bm(buf), i64::from(n)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_unlinkat(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `unlinkat(2)`.
            unsafe { niji_sys_unlinkat(f(dir), s(path), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_renameat2(
        &self,
        old_dir: Fd,
        old: KStr<'_>,
        new_dir: Fd,
        new: KStr<'_>,
        flags: u32,
    ) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `renameat2(2)`.
            unsafe { niji_sys_renameat2(f(old_dir), s(old), f(new_dir), s(new), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fchmodat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchmodat(2)`.
            unsafe { niji_sys_fchmodat(f(dir), s(path), u(mode)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fchmodat2(&self, dir: Fd, path: KStr<'_>, mode: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchmodat2(2)`.
            unsafe { niji_sys_fchmodat2(f(dir), s(path), u(mode), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fchmod(&self, fd: Fd, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchmod(2)`.
            unsafe { niji_sys_fchmod(f(fd), u(mode)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fchownat(&self, dir: Fd, path: KStr<'_>, uid: u32, gid: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchownat(2)`.
            unsafe { niji_sys_fchownat(f(dir), s(path), u(uid), u(gid), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fchown(&self, fd: Fd, uid: u32, gid: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fchown(2)`.
            unsafe { niji_sys_fchown(f(fd), u(uid), u(gid)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_faccessat(&self, dir: Fd, path: KStr<'_>, mode: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `faccessat(2)`.
            unsafe { niji_sys_faccessat(f(dir), s(path), u(mode)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_faccessat2(&self, dir: Fd, path: KStr<'_>, mode: u32, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `faccessat2(2)`.
            unsafe { niji_sys_faccessat2(f(dir), s(path), u(mode), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_utimensat(
        &self,
        dir: Fd,
        path: Option<KStr<'_>>,
        times: Option<&[Timespec; 2]>,
        flags: u32,
    ) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `utimensat(2)`.
            unsafe { niji_sys_utimensat(f(dir), os(path), oc(times), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_setxattr(
        &self,
        path: KStr<'_>,
        nofollow: bool,
        name: KStr<'_>,
        value: &[u8],
        flags: u32,
    ) -> KResult<()> {
        unit(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lsetxattr(2)`.
            unsafe { niji_sys_lsetxattr(s(path), s(name), b(value), z(value.len()), u(flags)) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `setxattr(2)`.
            unsafe { niji_sys_setxattr(s(path), s(name), b(value), z(value.len()), u(flags)) }
        })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fsetxattr(&self, fd: Fd, name: KStr<'_>, value: &[u8], flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsetxattr(2)`.
            unsafe { niji_sys_fsetxattr(f(fd), s(name), b(value), z(value.len()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_getxattr(
        &self,
        path: KStr<'_>,
        nofollow: bool,
        name: KStr<'_>,
        buf: &mut [u8],
    ) -> KResult<usize> {
        size(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lgetxattr(2)`.
            unsafe { niji_sys_lgetxattr(s(path), s(name), bm(buf), z(buf.len())) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `getxattr(2)`.
            unsafe { niji_sys_getxattr(s(path), s(name), bm(buf), z(buf.len())) }
        })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fgetxattr(&self, fd: Fd, name: KStr<'_>, buf: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fgetxattr(2)`.
            unsafe { niji_sys_fgetxattr(f(fd), s(name), bm(buf), z(buf.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_listxattr(&self, path: KStr<'_>, nofollow: bool, buf: &mut [u8]) -> KResult<usize> {
        size(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `llistxattr(2)`.
            unsafe { niji_sys_llistxattr(s(path), bm(buf), z(buf.len())) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `listxattr(2)`.
            unsafe { niji_sys_listxattr(s(path), bm(buf), z(buf.len())) }
        })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_flistxattr(&self, fd: Fd, buf: &mut [u8]) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `flistxattr(2)`.
            unsafe { niji_sys_flistxattr(f(fd), bm(buf), z(buf.len())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_removexattr(&self, path: KStr<'_>, nofollow: bool, name: KStr<'_>) -> KResult<()> {
        unit(if nofollow {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `lremovexattr(2)`.
            unsafe { niji_sys_lremovexattr(s(path), s(name)) }
        } else {
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `removexattr(2)`.
            unsafe { niji_sys_removexattr(s(path), s(name)) }
        })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fremovexattr(&self, fd: Fd, name: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fremovexattr(2)`.
            unsafe { niji_sys_fremovexattr(f(fd), s(name)) })
    }

    // ------------------------------------------------------------ mounting
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mount(
        &self,
        source: Option<KStr<'_>>,
        target: KStr<'_>,
        fstype: Option<KStr<'_>>,
        flags: u64,
        data: Option<KStr<'_>>,
    ) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mount(2)`.
            unsafe { niji_sys_mount(os(source), s(target), os(fstype), flags as i64, os(data)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_umount2(&self, target: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `umount2(2)`.
            unsafe { niji_sys_umount2(s(target), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_pivot_root(&self, new_root: KStr<'_>, put_old: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `pivot_root(2)`.
            unsafe { niji_sys_pivot_root(s(new_root), s(put_old)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fsopen(&self, fstype: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsopen(2)`.
            unsafe { niji_sys_fsopen(s(fstype), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fsconfig(
        &self,
        fd: Fd,
        cmd: FsconfigCmd,
        key: Option<KStr<'_>>,
        value: FsValue<'_>,
        aux: i32,
    ) -> KResult<()> {
        let v = match value {
            FsValue::None => ptr::null(),
            FsValue::Str(k) => s(k),
            FsValue::Binary(bytes) => b(bytes),
        };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsconfig(2)`.
            unsafe { niji_sys_fsconfig(f(fd), u(cmd.code()), os(key), v, i64::from(aux)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fsmount(&self, fd: Fd, flags: u32, attrs: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fsmount(2)`.
            unsafe { niji_sys_fsmount(f(fd), u(flags), u(attrs)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_fspick(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `fspick(2)`.
            unsafe { niji_sys_fspick(f(dir), s(path), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_move_mount(
        &self,
        from_dir: Fd,
        from: KStr<'_>,
        to_dir: Fd,
        to: KStr<'_>,
        flags: u32,
    ) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `move_mount(2)`.
            unsafe { niji_sys_move_mount(f(from_dir), s(from), f(to_dir), s(to), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_open_tree(&self, dir: Fd, path: KStr<'_>, flags: u32) -> KResult<Fd> {
        fdr(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `open_tree(2)`.
            unsafe { niji_sys_open_tree(f(dir), s(path), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_mount_setattr(&self, dir: Fd, path: KStr<'_>, flags: u32, attr: &MountAttr) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `mount_setattr(2)`.
            unsafe { niji_sys_mount_setattr(f(dir), s(path), u(flags), c(attr), z(size_of::<MountAttr>())) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_swapon(&self, path: KStr<'_>, flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `swapon(2)`.
            unsafe { niji_sys_swapon(s(path), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_swapoff(&self, path: KStr<'_>) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `swapoff(2)`.
            unsafe { niji_sys_swapoff(s(path)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_quotactl(
        &self,
        cmd: QuotaCmd,
        qtype: u32,
        special: Option<KStr<'_>>,
        id: i32,
        buf: &mut [u8],
    ) -> KResult<()> {
        if buf.len() < cmd.buffer_len() {
            return Err(Errno::EINVAL);
        }
        let addr = if cmd.buffer_len() == 0 { ptr::null_mut() } else { bm(buf) };
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `quotactl(2)`.
            unsafe { niji_sys_quotactl(u((cmd.code() << 8) | (qtype & 0xff)), os(special), i64::from(id), addr) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_statmount(&self, req: &MntIdReq, buf: &mut [u8], flags: u32) -> KResult<()> {
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `statmount(2)`.
            unsafe { niji_sys_statmount(c(req), bm(buf), z(buf.len()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_listmount(&self, req: &MntIdReq, ids: &mut [u64], flags: u32) -> KResult<usize> {
        size(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `listmount(2)`.
            unsafe { niji_sys_listmount(c(req), ids.as_mut_ptr().cast(), z(ids.len()), u(flags)) })
    }
    #[inline(always)]
    // UNSAFE(extern): calls the C/assembly FFI layer.
    #[allow(unsafe_code)]
    pub(super) fn sys_quotactl_on(
        &self,
        qtype: u32,
        special: KStr<'_>,
        format: i32,
        quota_file: KStr<'_>,
    ) -> KResult<()> {
        // Q_QUOTAON reads the quota file name through `addr` (the table's `p` kind covers both
        // directions; this command only reads).
        unit(
            // UNSAFE(extern) SAFETY: CSys passes validated Rust references/slices and kernel arguments to `quotactl(2)`.
            unsafe { niji_sys_quotactl(u((0x80_0002 << 8) | (qtype & 0xff)), s(special), i64::from(format), s(quota_file).cast_mut()) })
    }
}
