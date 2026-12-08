# SYSCALL-NR-SWEEP: system calls per exported wrapper, stock against libniji (x86_64, report only)

Branch `task/syscall-nr-sweep`, based on next 694433c14. Report only: no wrapper changed (owner 12-01).
Reference: glibc 2.39 (Ubuntu 2.39-0ubuntu8.9), kernel 6.8, Zen 1 host (keke, role n2). libniji: products
built from the same next head. Tool: `tools/syscall_sweep/` (README there). 319 probes, each run 3 times per
library, window 1 = first call in the process, window 2 = an ordinary repeat. Raw data: keke
`/dev/shm/claude/SYSCALL-NR-SWEEP/full3/` (results.json, report.md, traces), ENOSYS runs in `enosys1/`.

**232 of 319 probes issue identical call sequences in both windows** (equal rows counted, not listed). They
include every brief family not in the table below: dup/dup2/dup3, pipe/pipe2 (both pipe2), open/open64/openat
(openat), stat/lstat/fstatat (newfstatat), fstat (fstat), statx, select/pselect (pselect6), ppoll, epoll_pwait,
epoll_pwait2, wait/waitpid/wait3/wait4 (wait4), waitid, sigprocmask/pthread_sigmask, sigaction/signal,
sigsuspend/sigtimedwait/sigwait, fork (clone), vfork, clone, fexecve (execveat), exec*, exit/_exit/return
(exit_group), time/gettimeofday/clock_gettime realtime, monotonic, boottime, coarse, tai (vDSO, no call on either
side) and cpu clocks (clock_gettime), nanosleep/usleep/sleep (clock_nanosleep), sendfile, send/sendto (sendto),
recv/recvfrom (recvfrom), sendmsg/recvmsg/sendmmsg/recvmmsg, getdents via readdir (getdents64 both),
getrlimit/setrlimit (prlimit64), getrandom/arc4random, mmap/munmap/mprotect/mremap/madvise, timers, sockets.

## Differences, by likely impact

Filters read from source (non-glibc): dhcpcd 10.1.0 `src/privsep-linux.c` (allowlist, default KILL); chrony
4.6.1 `sys_linux.c` (allowlist, KILL at `-F 1`, the Debian default in `debian/chrony.default`); openssh 10.0
`sandbox-seccomp-filter.c` (sshd preauth: allowlist, KILL; openat and the stat family return EACCES); man-db
2.13.1 `lib/sandbox.c` (allowlist, default ERRNO ENOSYS). `file` 5.46 has a filter but Debian builds it
`--disable-libseccomp`.

| # | function | stock issues | libniji issues | extra on first use (libniji) | risk |
|---|---|---|---|---|---|
| 1 | accept | accept | accept4 | - | KILL under allowlists listing accept only: dhcpcd privsep (Yohane's SIGSYS; SECCOMP-ACCEPT-NR) and chronyd -F 1 (`socket.c` accept() for NTS-KE). |
| 2 | rename, renameat | rename, renameat | renameat2; **no fallback**: with renameat2 failing ENOSYS, rename() fails | - | A filter (or container profile) that lacks renameat2 kills it or makes rename() fail where stock works. chrony allows renameat2; dhcpcd, sshd preauth allow no rename. |
| 3 | localtime, localtime_r, mktime, tzset (also via pthread_once) | first use: openat fstat read lseek close (+ brk getrandom); repeat: newfstatat /etc/localtime | first use: openat fstat read close + **prctl(PR_GET_TSC)** + mmap munmap; repeat: nothing (tzset: newfstatat + a /proc read, row 4) | prctl | prctl is in no filter read here: KILL if a process's first local-time call runs under the filter. dhcpcd `logerr.c` logprintdate() calls localtime_r for dated log lines. |
| 4 | first realloc that takes the mremap path (seen in realloc growth, NSS lookups, perror, a second tzset) | brk / mremap | openat+read+close `/proc/sys/vm/mmap_min_addr`, then mmap/mremap | openat read close (once per process) | dhcpcd (no openat): KILL. sshd preauth: openat returns EACCES (must degrade quietly); a chroot without /proc: same. |
| 5 | pthread_create | clone3 (+ thread: madvise) | clone | prlimit64 (RLIMIT_STACK) | Filters that allow clone3 but not clone are rare; first-use prlimit64 is the #8984 shape (sshd preauth, dhcpcd: no prlimit64). |
| 6 | epoll_wait | epoll_wait | epoll_pwait | - | Allowlists naming only epoll_wait: KILL (dhcpcd, man-db list both). |
| 7 | poll | poll | ppoll | - | Allowlists naming only poll (sshd, chrony, man-db list both; dhcpcd lists ppoll only, so libniji helps there). |
| 8 | malloc, calloc, realloc, posix_memalign, aligned_alloc, valloc, strdup and every first allocation (stdio, opendir, getline, ...) | getrandom brk brk | mmap (32 MiB reserve, MAP_NORESERVE) munmap munmap | mmap munmap | brk-only allocator filters; mmap flag checks (sshd: the MALLOC-SECCOMP-SSHD shape). aligned_alloc adds munmap per call. |
| 9 | fopen, tmpfile, popen, first stdout/stderr write (printf, puts, perror, fprintf), setvbuf | stdout: fstat; fopen: none | ioctl(TCGETS) per FILE; a read stream adds lseek | ioctl | Filters restricting ioctl by request (sshd preauth allows ioctl only by argument; chrony, dhcpcd allow ioctl). |
| 10 | NSS: getpwnam, getpwuid, getgrgid, getgrouplist, getservbyname, getlogin; getaddrinfo, getnameinfo | socket+connect twice, then file reads | stat+read nsswitch.conf, open `/dev/shm/niji-nscache-<uid>` O_RDWR, mmap MAP_SHARED, fstatfs, stat /proc/self/ns/user, get[e]uid/gid; no socket; numeric getaddrinfo/getnameinfo also read nsswitch.conf, host.conf | fstatfs, shared mapping | fstatfs and a writable shared file are absent from most allowlists (sshd preauth, dhcpcd, chrony). Lookups usually precede sandboxing. |
| 11 | access; faccessat (flags 0); euidaccess | access; faccessat2; access + newfstatat + id calls | faccessat; faccessat; faccessat2 (falls back to faccessat on ENOSYS) | - | Allowlists naming only access (dhcpcd none; chrony lists access and faccessat, not faccessat2: libniji euidaccess falls back). |
| 12 | unlink, remove, rmdir, mkdir, mkdtemp, link, symlink, readlink, realpath, chmod, chown, lchown, creat | legacy calls (unlink, rmdir, mkdir, link, symlink, readlink, chmod, chown, lchown, creat) | the *at forms (unlinkat, mkdirat, linkat, symlinkat, readlinkat, fchmodat, fchownat, openat) | - | Allowlists naming the legacy call only. chrony lists both forms of each it allows; man-db lists readlink/readlinkat; none read here lists only the legacy form. |
| 13 | inotify_init, epoll_create | inotify_init, epoll_create | inotify_init1, epoll_create1 | - | Same shape; low (both added 2.6.27). |
| 14 | getloadavg | sysinfo | openat/read/close /proc/loadavg | - | Filters without openat (dhcpcd) or without /proc. |
| 15 | sysconf(_SC_NPROCESSORS_CONF) | openat read close | openat getdents64 close on /sys/devices/system/cpu | - | getdents64 missing from small allowlists (dhcpcd). |
| 16 | pthread_getattr_np (main thread) | ... fstat ... | + sched_getscheduler, sched_getparam | - | Rare in allowlists (sshd, dhcpcd none). |
| 17 | mkstemp, mkdtemp | openat / mkdir | getrandom per attempt | - | getrandom is in every list read here. |
| 18 | setuid, setgid, setresuid, setreuid | the set*id call | + getpid | - | Low: getpid is near-universal. |
| 19 | raise | gettid getpid tgkill | rt_sigprocmask, getpid gettid tgkill, rt_sigprocmask | - | Low: rt_sigprocmask is near-universal; tgkill matters equally to both. |
| 20 | dlopen, dlsym(RTLD_DEFAULT) | (no lseek) | lseek on ld.so.cache and each object; first dlsym 7 mmap | - | Low; dlopen under a filter is rare. |
| 21 | posix_spawn, posix_spawnp, system, popen (clone3 failing ENOSYS) | clone3, then clone(CLONE_VM\|CLONE_VFORK) | clone3, clone3 without CLONE_VM, then clone(CLONE_VFORK) without CLONE_VM | - | Works, but under clone3-ENOSYS profiles (older container runtimes) the child copies the address space. Cost, not breakage. |

Omissions (libniji issues fewer calls; no allowlist risk): gettid (cached, no call), pthread_kill (no gettid),
localtime/mktime repeat (no stat of /etc/localtime), strftime (no zone load), opendir/readdir/scandir (no fstat),
free of a large block and later large mallocs (deferred munmap, no brk). Order/count only: abort, posix_spawn*,
system (child sigprocmask count), get_nprocs/_SC_NPROCESSORS_ONLN (one extra read).

Start-up (execve to main, getpid probe, libniji's loader as PT_INTERP; matters for systemd SystemCallFilter=,
which applies before exec): libniji only `uname`, `get_mempolicy`, a second `arch_prctl`; stock only `access`
(/etc/ld.so.preload, libniji opens it instead), `brk`, `read`, `munmap`. Not compared further.

## Not covered

Privileged calls (mount, chroot, setgroups, capset, reboot, settimeofday, adjtimex, sched_setscheduler), SysV and
POSIX IPC (mq_*, shm_open, sem_open), xattr, aio and io_uring wrappers, ptrace, fanotify, quotas, old-ABI symbol
versions (__xstat and friends), locale loading with a real locale, iconv, DNS over the network, a syslog send
past connect, contended mutexes and cancellation, environments without vDSO. Start-up was compared for one probe
only; every other probe ran libniji through an explicit loader call.

## Decisions in force, open questions, next step

- Report only; fixes are the owner's, case by case. Rows 1 (SECCOMP-ACCEPT-NR, briefed), 2, 3 and 4 are the
  likely blocker candidates; row 2 also fails without any filter only on kernels before 3.15.
- Not to redo: the sweep reruns in under two minutes (`run.py --repeat 3`); add probes to `probes.c`.
- Next: owner rules per row; a fix story can add its probe here and use `--enosys` to prove a fallback.
