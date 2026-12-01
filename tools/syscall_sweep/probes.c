/* Syscall sweep probes: which system calls does each exported wrapper issue on x86_64?
 *
 * Clean room: this program calls only public interfaces (man-pages, POSIX). It is run as a black box
 * under the reference C library and under libniji by run.py, which traces it with strace and compares
 * the call sequences. Nothing here is derived from any C library's source.
 *
 * Usage: ./probes --list        print the probe names
 *        ./probes <name>        run one probe
 *
 * A probe is an optional prep(i) and a body(i). The driver runs
 *     prep(0) MARK1 body(0) MARK2 prep(1) MARK3 body(1) MARK4
 * so window 1 (MARK1..MARK2) is the first call in the process and window 2 (MARK3..MARK4) an ordinary
 * repeat. A "once" probe (exec, exit and the like) has only window 1, which has no MARK2 and ends
 * at the process's execve or at its exit. The markers are raw write(-1, "@@SWEEP:<n>", ...)
 * system calls issued with inline assembly, so no C library code runs for them.
 *
 * With SWEEP_ENOSYS=<nr>,<nr>,... in the environment, a seccomp filter installed before prep(0) makes those
 * system call numbers fail with ENOSYS (as a container profile does for calls it does not know), so the trace
 * shows whether the library falls back to another call.
 *
 * Probes run in a fresh directory that run.py fills with fixtures: f.dat and g.dat (4096 bytes each),
 * d/ (holding a and b) and l (a symbolic link to f.dat).
 */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <grp.h>
#include <locale.h>
#include <netdb.h>
#include <poll.h>
#include <pthread.h>
#include <pwd.h>
#include <sched.h>
#include <semaphore.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/file.h>
#include <sys/inotify.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/prctl.h>
#include <sys/random.h>
#include <sys/resource.h>
#include <sys/select.h>
#include <sys/sendfile.h>
#include <sys/signalfd.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/statfs.h>
#include <sys/statvfs.h>
#include <sys/syscall.h>
#include <sys/sysinfo.h>
#include <sys/time.h>
#include <sys/timerfd.h>
#include <sys/times.h>
#include <sys/uio.h>
#include <sys/un.h>
#include <sys/utsname.h>
#include <sys/wait.h>
#include <syslog.h>
#include <termios.h>
#include <time.h>
#include <unistd.h>
#include <utime.h>
#include <linux/audit.h>
#include <linux/filter.h>
#include <linux/seccomp.h>

static void mark(int n)
{
    static char msg[] = "@@SWEEP:0";
    msg[8] = (char)('0' + n);
    long ret;
    __asm__ volatile("syscall"
                     : "=a"(ret)
                     : "0"(1L), "D"(-1L), "S"(msg), "d"(sizeof msg - 1)
                     : "rcx", "r11", "memory");
    (void)ret;
}

/* Values that prep() makes and body() uses. */
static int fd, fd2, sv[2], pp[2], lfd, efd, ep, cfd[2];
static pid_t kid;
static void *mem;
static char name[48];
static volatile sig_atomic_t hits;
static sigset_t set;

static void on_sig(int s) { (void)s; hits++; }
static void *thr(void *a) { return a; }
static int clone_fn(void *a) { (void)a; return 0; }
static char stack[65536] __attribute__((aligned(16)));
static void child_exits(void)
{
    kid = fork();
    if (kid == 0) _exit(0);
    /* Let the child become a zombie before the window, so the wait does not block. */
    siginfo_t si;
    waitid(P_PID, (id_t)kid, &si, WEXITED | WNOWAIT);
}
static void uname_(int i) { snprintf(name, sizeof name, "n%d", i); }
static void listener(void)
{
    struct sockaddr_un a = {.sun_family = AF_UNIX};
    snprintf(a.sun_path + 1, sizeof a.sun_path - 1, "sweep-%d", (int)getpid());
    socklen_t len = (socklen_t)(offsetof(struct sockaddr_un, sun_path) + 1 + strlen(a.sun_path + 1));
    lfd = socket(AF_UNIX, SOCK_STREAM, 0);
    bind(lfd, (struct sockaddr *)&a, len);
    listen(lfd, 4);
    for (int k = 0; k < 2; k++) {
        cfd[k] = socket(AF_UNIX, SOCK_STREAM, 0);
        connect(cfd[k], (struct sockaddr *)&a, len);
    }
}

#define B(nm) static void b_##nm(int i)
#define R(nm) static void r_##nm(int i)
#define U (void)i

/* ---- time ---- */
B(time) { U; (void)time(NULL); }
B(gettimeofday) { U; struct timeval t; gettimeofday(&t, NULL); }
B(clock_gettime_realtime) { U; struct timespec t; clock_gettime(CLOCK_REALTIME, &t); }
B(clock_gettime_monotonic) { U; struct timespec t; clock_gettime(CLOCK_MONOTONIC, &t); }
B(clock_gettime_boottime) { U; struct timespec t; clock_gettime(CLOCK_BOOTTIME, &t); }
B(clock_gettime_coarse) { U; struct timespec t; clock_gettime(CLOCK_REALTIME_COARSE, &t); }
B(clock_gettime_tai) { U; struct timespec t; clock_gettime(CLOCK_TAI, &t); }
B(clock_gettime_process_cputime) { U; struct timespec t; clock_gettime(CLOCK_PROCESS_CPUTIME_ID, &t); }
B(clock_gettime_thread_cputime) { U; struct timespec t; clock_gettime(CLOCK_THREAD_CPUTIME_ID, &t); }
B(clock_getres) { U; struct timespec t; clock_getres(CLOCK_MONOTONIC, &t); }
B(clock) { U; (void)clock(); }
B(times) { U; struct tms t; times(&t); }
B(nanosleep) { U; struct timespec t = {0, 1}; nanosleep(&t, NULL); }
B(clock_nanosleep) { U; struct timespec t = {0, 1}; clock_nanosleep(CLOCK_MONOTONIC, 0, &t, NULL); }
B(usleep) { U; usleep(1); }
B(sleep0) { U; sleep(0); }
B(localtime) { U; time_t t = 0; (void)localtime(&t); }
B(localtime_r) { U; time_t t = 0; struct tm tm; localtime_r(&t, &tm); }
B(mktime) { U; struct tm tm = {.tm_year = 100, .tm_mday = 1}; (void)mktime(&tm); }
B(tzset) { U; tzset(); }
B(strftime) { U; char b[64]; time_t t = 0; struct tm tm; gmtime_r(&t, &tm); strftime(b, sizeof b, "%c %Z", &tm); }

/* ---- files and descriptors ---- */
R(close_file) { if (i) close(fd); }
B(open) { U; fd = open("f.dat", O_RDONLY); }
B(open_creat) { snprintf(name, sizeof name, "c%d", i); fd = open(name, O_WRONLY | O_CREAT | O_TRUNC, 0600); }
B(open64) { U; fd = open64("f.dat", O_RDONLY); }
B(openat_cwd) { U; fd = openat(AT_FDCWD, "f.dat", O_RDONLY); }
R(dirfd) { if (i) close(fd); else fd2 = open("d", O_RDONLY | O_DIRECTORY); }
B(openat_dir) { U; fd = openat(fd2, "a", O_RDONLY); }
B(creat) { snprintf(name, sizeof name, "k%d", i); fd = creat(name, 0600); }
R(fopen) { U; }
B(fopen) { U; FILE *f = fopen("f.dat", "r"); fclose(f); }
B(fopen_read) { U; char b[16]; FILE *f = fopen("f.dat", "r"); (void)!fread(b, 1, sizeof b, f); fclose(f); }
B(fopen_write) { char b[16]; snprintf(b, sizeof b, "w%d", i); FILE *f = fopen(b, "w"); fputs("x\n", f); fclose(f); }
R(file) { if (!i) { fd = open("f.dat", O_RDWR); fd2 = open("g.dat", O_RDWR); } }
B(close) { U; close(dup(fd)); }
B(dup) { U; fd2 = dup(fd); }
B(dup2) { U; dup2(fd, 40); }
B(dup3) { U; dup3(fd, 41, O_CLOEXEC); }
B(fcntl_dupfd) { U; fcntl(fd, F_DUPFD_CLOEXEC, 50); }
B(fcntl_getfl) { U; fcntl(fd, F_GETFL); }
B(fcntl_setfd) { U; fcntl(fd, F_SETFD, FD_CLOEXEC); }
B(fcntl_setlk) { U; struct flock l = {.l_type = F_WRLCK, .l_whence = SEEK_SET}; fcntl(fd, F_SETLK, &l); }
B(fcntl_ofd_setlk) { U; struct flock l = {.l_type = F_WRLCK, .l_whence = SEEK_SET}; fcntl(fd, F_OFD_SETLK, &l); }
B(flock) { U; flock(fd, LOCK_EX); }
B(lockf) { U; lockf(fd, F_TLOCK, 0); }
B(pipe) { U; pipe(pp); }
B(pipe2) { U; pipe2(pp, O_CLOEXEC); }
B(read) { U; char b[8]; (void)!read(fd, b, sizeof b); }
B(write) { U; (void)!write(fd2, "x", 1); }
B(pread) { U; char b[8]; (void)!pread(fd, b, sizeof b, 8); }
B(pread64) { U; char b[8]; (void)!pread64(fd, b, sizeof b, 8); }
B(pwrite) { U; (void)!pwrite(fd2, "x", 1, 8); }
B(readv) { U; char b[8]; struct iovec v = {b, 8}; (void)!readv(fd, &v, 1); }
B(writev) { U; struct iovec v = {"x", 1}; (void)!writev(fd2, &v, 1); }
B(preadv) { U; char b[8]; struct iovec v = {b, 8}; (void)!preadv(fd, &v, 1, 0); }
B(pwritev) { U; struct iovec v = {"x", 1}; (void)!pwritev(fd2, &v, 1, 0); }
B(preadv2) { U; char b[8]; struct iovec v = {b, 8}; (void)!preadv2(fd, &v, 1, 0, 0); }
B(pwritev2) { U; struct iovec v = {"x", 1}; (void)!pwritev2(fd2, &v, 1, 0, 0); }
B(lseek) { U; lseek(fd, 0, SEEK_SET); }
B(lseek64) { U; lseek64(fd, 0, SEEK_SET); }
B(fsync) { U; fsync(fd2); }
B(fdatasync) { U; fdatasync(fd2); }
B(syncfs) { U; syncfs(fd2); }
B(ftruncate) { U; (void)!ftruncate(fd2, 4096); }
B(truncate) { U; (void)!truncate("g.dat", 4096); }
B(fallocate) { U; fallocate(fd2, 0, 0, 4096); }
B(posix_fallocate) { U; posix_fallocate(fd2, 0, 4096); }
B(posix_fadvise) { U; posix_fadvise(fd, 0, 0, POSIX_FADV_SEQUENTIAL); }
B(readahead) { U; readahead(fd, 0, 4096); }
B(sendfile) { U; off_t o = 0; sendfile(fd2, fd, &o, 16); }
B(copy_file_range) { U; off64_t a = 0, b = 0; copy_file_range(fd, &a, fd2, &b, 16, 0); }
R(splice) { if (!i) { fd = open("f.dat", O_RDONLY); pipe(pp); } }
B(splice) { U; loff_t o = 0; splice(fd, &o, pp[1], NULL, 16, 0); }
B(isatty) { U; isatty(fd); }
B(tcgetattr) { U; struct termios t; tcgetattr(fd, &t); }
B(ioctl_fionread) { U; int n; ioctl(fd, FIONREAD, &n); }
B(fstat) { U; struct stat st; fstat(fd, &st); }
B(fstat64) { U; struct stat64 st; fstat64(fd, &st); }
B(stat) { U; struct stat st; stat("f.dat", &st); }
B(stat64) { U; struct stat64 st; stat64("f.dat", &st); }
B(lstat) { U; struct stat st; lstat("l", &st); }
B(lstat64) { U; struct stat64 st; lstat64("l", &st); }
B(fstatat) { U; struct stat st; fstatat(AT_FDCWD, "f.dat", &st, 0); }
B(fstatat_empty_path) { U; struct stat st; fstatat(fd, "", &st, AT_EMPTY_PATH); }
B(fstatat64) { U; struct stat64 st; fstatat64(AT_FDCWD, "f.dat", &st, AT_SYMLINK_NOFOLLOW); }
B(statx) { U; struct statx st; statx(AT_FDCWD, "f.dat", 0, STATX_BASIC_STATS, &st); }
B(statfs) { U; struct statfs st; statfs(".", &st); }
B(fstatfs) { U; struct statfs st; fstatfs(fd, &st); }
B(statvfs) { U; struct statvfs st; statvfs(".", &st); }
B(fstatvfs) { U; struct statvfs st; fstatvfs(fd, &st); }
B(access) { U; access("f.dat", R_OK); }
B(faccessat) { U; faccessat(AT_FDCWD, "f.dat", R_OK, 0); }
B(faccessat_eaccess) { U; faccessat(AT_FDCWD, "f.dat", R_OK, AT_EACCESS); }
B(euidaccess) { U; euidaccess("f.dat", R_OK); }
B(readlink) { U; char b[64]; (void)!readlink("l", b, sizeof b); }
B(readlinkat) { U; char b[64]; (void)!readlinkat(AT_FDCWD, "l", b, sizeof b); }
B(realpath) { U; char b[4096]; (void)!realpath("d/../l", b); }
B(getcwd) { U; char b[4096]; (void)!getcwd(b, sizeof b); }
B(get_current_dir_name) { U; free(get_current_dir_name()); }
B(chdir) { U; (void)!chdir("."); }
R(fchdir) { if (!i) fd = open(".", O_RDONLY | O_DIRECTORY); }
B(fchdir) { U; (void)!fchdir(fd); }
B(mkdir) { uname_(i); mkdir(name, 0700); }
R(rmdir) { uname_(i); mkdir(name, 0700); }
B(rmdir) { U; rmdir(name); }
R(mkfile) { uname_(i); close(open(name, O_WRONLY | O_CREAT, 0600)); }
B(unlink) { U; unlink(name); }
B(unlinkat) { U; unlinkat(AT_FDCWD, name, 0); }
B(remove) { U; remove(name); }
B(rename) { U; char b[64]; snprintf(b, sizeof b, "%s.r", name); rename(name, b); }
B(renameat) { U; char b[64]; snprintf(b, sizeof b, "%s.r", name); renameat(AT_FDCWD, name, AT_FDCWD, b); }
B(renameat2) { U; char b[64]; snprintf(b, sizeof b, "%s.r", name); renameat2(AT_FDCWD, name, AT_FDCWD, b, RENAME_NOREPLACE); }
B(link) { U; char b[64]; snprintf(b, sizeof b, "%s.h", name); link(name, b); }
B(linkat) { U; char b[64]; snprintf(b, sizeof b, "%s.h", name); linkat(AT_FDCWD, name, AT_FDCWD, b, 0); }
B(symlink) { uname_(i); (void)!symlink("f.dat", name); }
B(symlinkat) { uname_(i); (void)!symlinkat("f.dat", AT_FDCWD, name); }
B(mkfifo) { uname_(i); mkfifo(name, 0600); }
B(mknod) { uname_(i); mknod(name, S_IFIFO | 0600, 0); }
B(chmod) { U; chmod("g.dat", 0644); }
B(fchmod) { U; fchmod(fd2, 0644); }
B(fchmodat) { U; fchmodat(AT_FDCWD, "g.dat", 0644, 0); }
B(chown) { U; (void)!chown("g.dat", getuid(), getgid()); }
B(fchown) { U; (void)!fchown(fd2, (uid_t)-1, (gid_t)-1); }
B(lchown) { U; (void)!lchown("l", (uid_t)-1, (gid_t)-1); }
B(fchownat) { U; (void)!fchownat(AT_FDCWD, "g.dat", (uid_t)-1, (gid_t)-1, 0); }
B(utime) { U; utime("g.dat", NULL); }
B(utimes) { U; utimes("g.dat", NULL); }
B(utimensat) { U; utimensat(AT_FDCWD, "g.dat", NULL, 0); }
B(futimens) { U; futimens(fd2, NULL); }
B(futimes) { U; futimes(fd2, NULL); }
B(lutimes) { U; lutimes("l", NULL); }
B(umask) { U; umask(022); }
B(mkstemp) { U; char b[] = "tXXXXXX"; fd = mkstemp(b); }
B(mkdtemp) { U; char b[] = "tXXXXXX"; (void)!mkdtemp(b); }
B(tmpfile) { U; FILE *f = tmpfile(); if (f) fclose(f); }
B(opendir) { U; DIR *d = opendir("d"); closedir(d); }
B(readdir) { U; DIR *d = opendir("d"); while (readdir(d)) {} closedir(d); }
B(scandir) { U; struct dirent **l; int n = scandir("d", &l, NULL, alphasort); while (n-- > 0) free(l[n]); if (n >= -1) free(l); }
B(fdopendir) { U; DIR *d = fdopendir(open("d", O_RDONLY | O_DIRECTORY)); while (readdir(d)) {} closedir(d); }
B(close_range) { U; int a = dup(0); close_range((unsigned)a, (unsigned)a, 0); }
B(closefrom) { U; (void)dup2(0, 90); closefrom(90); }
B(memfd_create) { U; close(memfd_create("sweep", MFD_CLOEXEC)); }
B(sync) { U; sync(); }

/* ---- poll and event descriptors ---- */
R(pipe_ready) { if (!i) { pipe(pp); (void)!write(pp[1], "x", 1); } }
B(poll) { U; struct pollfd p = {pp[0], POLLIN, 0}; poll(&p, 1, 0); }
B(ppoll) { U; struct pollfd p = {pp[0], POLLIN, 0}; struct timespec t = {0, 0}; ppoll(&p, 1, &t, NULL); }
B(select) { U; fd_set r; FD_ZERO(&r); FD_SET(pp[0], &r); struct timeval t = {0, 0}; select(pp[0] + 1, &r, NULL, NULL, &t); }
B(pselect) { U; fd_set r; FD_ZERO(&r); FD_SET(pp[0], &r); struct timespec t = {0, 0}; pselect(pp[0] + 1, &r, NULL, NULL, &t, NULL); }
B(epoll_create) { U; close(epoll_create(1)); }
B(epoll_create1) { U; close(epoll_create1(EPOLL_CLOEXEC)); }
R(epoll) { if (!i) { pipe(pp); (void)!write(pp[1], "x", 1); ep = epoll_create1(0); struct epoll_event e = {EPOLLIN, {0}}; epoll_ctl(ep, EPOLL_CTL_ADD, pp[0], &e); } }
B(epoll_ctl) { U; struct epoll_event e = {EPOLLIN | EPOLLOUT, {0}}; epoll_ctl(ep, EPOLL_CTL_MOD, pp[0], &e); }
B(epoll_wait) { U; struct epoll_event e; epoll_wait(ep, &e, 1, 0); }
B(epoll_pwait) { U; struct epoll_event e; epoll_pwait(ep, &e, 1, 0, NULL); }
B(epoll_pwait2) { U; struct epoll_event e; struct timespec t = {0, 0}; epoll_pwait2(ep, &e, 1, &t, NULL); }
B(eventfd) { U; close(eventfd(0, EFD_CLOEXEC)); }
R(efd) { if (!i) efd = eventfd(1, 0); }
B(eventfd_write) { U; eventfd_write(efd, 1); }
B(eventfd_read) { U; eventfd_t v; eventfd_write(efd, 1); eventfd_read(efd, &v); }
B(timerfd) { U; int t = timerfd_create(CLOCK_MONOTONIC, TFD_CLOEXEC); struct itimerspec s = {{0, 0}, {10, 0}}; timerfd_settime(t, 0, &s, NULL); timerfd_gettime(t, &s); close(t); }
B(signalfd) { U; sigset_t s; sigemptyset(&s); sigaddset(&s, SIGUSR2); close(signalfd(-1, &s, SFD_CLOEXEC)); }
B(inotify_init) { U; close(inotify_init()); }
B(inotify_init1) { U; int n = inotify_init1(IN_CLOEXEC); inotify_add_watch(n, ".", IN_CREATE); close(n); }

/* ---- sockets ---- */
B(socket) { U; close(socket(AF_UNIX, SOCK_STREAM, 0)); }
B(socket_inet) { U; close(socket(AF_INET, SOCK_DGRAM | SOCK_CLOEXEC, 0)); }
B(socketpair) { U; socketpair(AF_UNIX, SOCK_STREAM, 0, sv); }
R(listener) { if (!i) listener(); }
B(accept) { U; accept(lfd, NULL, NULL); }
B(accept4) { U; accept4(lfd, NULL, NULL, SOCK_CLOEXEC); }
B(bind_listen) { U; struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; int s = socket(AF_INET, SOCK_STREAM, 0); bind(s, (struct sockaddr *)&a, sizeof a); listen(s, 1); close(s); }
B(connect_inet) { U; struct sockaddr_in a = {.sin_family = AF_INET, .sin_port = htons(9), .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; int s = socket(AF_INET, SOCK_DGRAM, 0); connect(s, (struct sockaddr *)&a, sizeof a); close(s); }
R(pair) { if (!i) socketpair(AF_UNIX, SOCK_DGRAM, 0, sv); }
B(getsockname) { U; struct sockaddr_un a; socklen_t l = sizeof a; getsockname(sv[0], (struct sockaddr *)&a, &l); }
B(getpeername) { U; struct sockaddr_un a; socklen_t l = sizeof a; getpeername(sv[0], (struct sockaddr *)&a, &l); }
B(getsockopt) { U; int v; socklen_t l = sizeof v; getsockopt(sv[0], SOL_SOCKET, SO_TYPE, &v, &l); }
B(setsockopt) { U; int v = 4096; setsockopt(sv[0], SOL_SOCKET, SO_SNDBUF, &v, sizeof v); }
B(shutdown) { U; int s[2]; socketpair(AF_UNIX, SOCK_STREAM, 0, s); shutdown(s[0], SHUT_RDWR); }
B(send) { U; send(sv[0], "x", 1, 0); }
B(recv) { U; char b[4]; send(sv[0], "x", 1, 0); recv(sv[1], b, sizeof b, 0); }
B(sendto) { U; sendto(sv[0], "x", 1, 0, NULL, 0); }
B(recvfrom) { U; char b[4]; send(sv[0], "x", 1, 0); recvfrom(sv[1], b, sizeof b, 0, NULL, NULL); }
B(sendmsg) { U; struct iovec v = {"x", 1}; struct msghdr m = {.msg_iov = &v, .msg_iovlen = 1}; sendmsg(sv[0], &m, 0); }
B(recvmsg) { U; char b[4]; struct iovec v = {b, 4}; struct msghdr m = {.msg_iov = &v, .msg_iovlen = 1}; send(sv[0], "x", 1, 0); recvmsg(sv[1], &m, 0); }
B(sendmmsg) { U; struct iovec v = {"x", 1}; struct mmsghdr m = {.msg_hdr = {.msg_iov = &v, .msg_iovlen = 1}}; sendmmsg(sv[0], &m, 1, 0); }
B(recvmmsg) { U; char b[4]; struct iovec v = {b, 4}; struct mmsghdr m = {.msg_hdr = {.msg_iov = &v, .msg_iovlen = 1}}; send(sv[0], "x", 1, 0); recvmmsg(sv[1], &m, 1, 0, NULL); }

/* ---- signals ---- */
R(handler) { if (!i) { signal(SIGUSR1, on_sig); sigemptyset(&set); sigaddset(&set, SIGUSR1); } }
B(sigprocmask) { U; sigset_t s, o; sigemptyset(&s); sigaddset(&s, SIGUSR2); sigprocmask(SIG_BLOCK, &s, &o); }
B(pthread_sigmask) { U; sigset_t s, o; sigemptyset(&s); sigaddset(&s, SIGUSR2); pthread_sigmask(SIG_BLOCK, &s, &o); }
B(sigprocmask_all) { U; sigset_t s, o; sigfillset(&s); sigprocmask(SIG_SETMASK, &s, &o); sigprocmask(SIG_SETMASK, &o, NULL); }
B(sigaction) { U; struct sigaction a = {.sa_handler = on_sig}; sigaction(SIGUSR2, &a, NULL); }
B(signal) { U; signal(SIGUSR2, on_sig); }
B(sigaltstack) { U; stack_t s = {.ss_sp = stack, .ss_size = sizeof stack}; sigaltstack(&s, NULL); }
B(sigpending) { U; sigset_t s; sigpending(&s); }
B(raise) { U; raise(SIGUSR1); }
B(kill) { U; kill(getpid(), SIGUSR1); }
B(killpg) { U; killpg(getpgrp(), 0); }
B(pthread_kill) { U; pthread_kill(pthread_self(), SIGUSR1); }
B(sigqueue) { U; union sigval v = {0}; sigqueue(getpid(), SIGUSR1, v); }
R(blocked) { if (!i) { signal(SIGUSR1, on_sig); sigemptyset(&set); sigaddset(&set, SIGUSR1); sigprocmask(SIG_BLOCK, &set, NULL); } raise(SIGUSR1); }
B(sigtimedwait) { U; struct timespec t = {0, 0}; sigtimedwait(&set, NULL, &t); }
B(sigwaitinfo) { U; siginfo_t si; sigwaitinfo(&set, &si); }
B(sigwait) { U; int s; sigwait(&set, &s); }
B(sigsuspend) { U; sigset_t s; sigemptyset(&s); sigsuspend(&s); }
B(alarm) { U; alarm(100); }
B(setitimer) { U; struct itimerval t = {{0, 0}, {100, 0}}; setitimer(ITIMER_REAL, &t, NULL); }
B(getitimer) { U; struct itimerval t; getitimer(ITIMER_REAL, &t); }
B(timer_create) { U; timer_t t; struct sigevent e = {.sigev_notify = SIGEV_NONE}; timer_create(CLOCK_MONOTONIC, &e, &t); struct itimerspec s = {{0, 0}, {10, 0}}; timer_settime(t, 0, &s, NULL); timer_gettime(t, &s); timer_delete(t); }

/* ---- processes ---- */
B(fork) { if (fork() == 0) _exit(0); (void)i; }
R(reap) { if (i) while (wait(NULL) > 0) {} }
B(vfork) { U; if (vfork() == 0) _exit(0); }
B(clone) { U; clone(clone_fn, stack + sizeof stack, SIGCHLD, NULL); }
B(posix_spawn) { U; pid_t p; char *a[] = {"true", NULL}; posix_spawn(&p, "/bin/true", NULL, NULL, a, NULL); }
B(posix_spawnp) { U; pid_t p; char *a[] = {"true", NULL}; posix_spawnp(&p, "true", NULL, NULL, a, NULL); }
B(system) { U; (void)!system("true"); }
B(popen) { U; FILE *f = popen("true", "r"); pclose(f); }
R(child) { U; child_exits(); }
B(wait) { U; wait(NULL); }
B(waitpid) { U; waitpid(kid, NULL, 0); }
B(wait3) { U; int s; wait3(&s, 0, NULL); }
B(wait4) { U; int s; struct rusage r; wait4(kid, &s, 0, &r); }
B(waitid) { U; siginfo_t si; waitid(P_PID, (id_t)kid, &si, WEXITED); }
B(execv) { U; char *a[] = {"true", NULL}; execv("/bin/true", a); }
B(execve) { U; char *a[] = {"true", NULL}; char *e[] = {NULL}; execve("/bin/true", a, e); }
B(execvp) { U; char *a[] = {"true", NULL}; execvp("true", a); }
B(execl) { U; execl("/bin/true", "true", (char *)NULL); }
B(execlp) { U; execlp("true", "true", (char *)NULL); }
B(fexecve) { U; char *a[] = {"true", NULL}; char *e[] = {NULL}; fexecve(open("/bin/true", O_RDONLY | O_CLOEXEC), a, e); }
B(exit) { U; exit(0); }
B(exit_buffered) { U; fputs("buffered", stdout); exit(0); }
B(_exit) { U; _exit(0); }
B(abort) { U; signal(SIGABRT, SIG_DFL); abort(); }
B(return_from_main) { U; }
B(getpid) { U; getpid(); }
B(getppid) { U; getppid(); }
B(gettid) { U; gettid(); }
B(getuid) { U; getuid(); geteuid(); getgid(); getegid(); }
B(getresuid) { U; uid_t a, b, c; getresuid(&a, &b, &c); gid_t x, y, z; getresgid(&x, &y, &z); }
B(getgroups) { U; gid_t g[64]; getgroups(64, g); }
B(setuid_same) { U; (void)!setuid(getuid()); }
B(setgid_same) { U; (void)!setgid(getgid()); }
B(setresuid_keep) { U; (void)!setresuid((uid_t)-1, (uid_t)-1, (uid_t)-1); }
B(setreuid_keep) { U; (void)!setreuid((uid_t)-1, (uid_t)-1); }
B(getpgrp) { U; getpgrp(); getpgid(0); getsid(0); }
B(setpgid) { U; setpgid(0, 0); }
B(getrlimit) { U; struct rlimit r; getrlimit(RLIMIT_NOFILE, &r); }
B(setrlimit) { U; struct rlimit r; getrlimit(RLIMIT_CORE, &r); setrlimit(RLIMIT_CORE, &r); }
B(prlimit) { U; struct rlimit r; prlimit(0, RLIMIT_STACK, NULL, &r); }
B(getrusage) { U; struct rusage r; getrusage(RUSAGE_SELF, &r); }
B(getpriority) { U; errno = 0; getpriority(PRIO_PROCESS, 0); }
B(nice0) { U; errno = 0; nice(0); }
B(sched_yield) { U; sched_yield(); }
B(sched_getaffinity) { U; cpu_set_t c; sched_getaffinity(0, sizeof c, &c); }
B(sched_getcpu) { U; sched_getcpu(); }
B(sched_getparam) { U; struct sched_param p; sched_getparam(0, &p); sched_getscheduler(0); sched_get_priority_max(SCHED_FIFO); }
B(sysconf_nprocessors_onln) { U; sysconf(_SC_NPROCESSORS_ONLN); }
B(sysconf_nprocessors_conf) { U; sysconf(_SC_NPROCESSORS_CONF); }
B(get_nprocs) { U; get_nprocs(); }
B(sysconf_pagesize) { U; sysconf(_SC_PAGESIZE); getpagesize(); }
B(sysconf_open_max) { U; sysconf(_SC_OPEN_MAX); }
B(sysconf_clk_tck) { U; sysconf(_SC_CLK_TCK); }
B(sysconf_phys_pages) { U; sysconf(_SC_PHYS_PAGES); }
B(getdtablesize) { U; getdtablesize(); }
B(sysinfo) { U; struct sysinfo s; sysinfo(&s); }
B(getloadavg) { U; double l[3]; getloadavg(l, 3); }
B(uname) { U; struct utsname u; uname(&u); }
B(gethostname) { U; char b[256]; gethostname(b, sizeof b); }
B(getdomainname) { U; char b[256]; getdomainname(b, sizeof b); }
B(prctl_get_name) { U; char b[16]; prctl(PR_GET_NAME, b); }
B(prctl_no_new_privs) { U; prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0); }
B(getrandom) { U; char b[16]; getrandom(b, sizeof b, 0); }
B(getentropy) { U; char b[16]; getentropy(b, sizeof b); }
B(arc4random) { U; (void)arc4random(); }
B(arc4random_buf) { U; char b[64]; arc4random_buf(b, sizeof b); }
B(rand) { U; srand(1); (void)rand(); }
B(getauxval) { U; (void)getauxval(6); }
B(getenv) { U; (void)getenv("HOME"); }
B(secure_getenv) { U; (void)secure_getenv("HOME"); }
B(getlogin) { U; (void)getlogin(); }
B(ttyname) { U; (void)ttyname(0); }
B(pidfd_open) { U; int p = pidfd_open(getpid(), 0); if (p >= 0) close(p); }

/* ---- memory ---- */
B(malloc_small) { U; mem = malloc(32); }
B(malloc_large) { U; mem = malloc(4 << 20); }
R(large) { if (i) free(mem); }
B(free_large) { U; free(mem); }
R(alloc_large) { U; mem = malloc(4 << 20); }
B(calloc) { U; mem = calloc(1, 64); }
B(realloc_grow) { U; void *p = malloc(64); p = realloc(p, 1 << 20); p = realloc(p, 8 << 20); free(p); }
B(posix_memalign) { U; void *p; posix_memalign(&p, 4096, 64); }
B(aligned_alloc) { U; mem = aligned_alloc(65536, 65536); }
B(valloc) { U; mem = valloc(64); }
B(malloc_many) { U; for (int k = 0; k < 4096; k++) mem = malloc(256); }
B(strdup) { U; free(strdup("sweep")); }
B(mmap_anon) { U; mem = mmap(NULL, 65536, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); }
B(mmap_file) { U; mem = mmap(NULL, 4096, PROT_READ, MAP_PRIVATE, fd, 0); }
R(map) { if (!i) { fd = open("f.dat", O_RDWR); } mem = mmap(NULL, 65536, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0); }
B(munmap) { U; munmap(mem, 65536); }
B(mprotect) { U; mprotect(mem, 4096, PROT_READ); }
B(mremap) { U; mremap(mem, 65536, 131072, MREMAP_MAYMOVE); }
B(madvise) { U; madvise(mem, 65536, MADV_DONTNEED); }
B(posix_madvise) { U; posix_madvise(mem, 65536, POSIX_MADV_NORMAL); }
B(mlock) { U; mlock(mem, 4096); munlock(mem, 4096); }
B(mincore) { U; unsigned char v[16]; mincore(mem, 65536, v); }
B(msync) { U; msync(mem, 4096, MS_ASYNC); }
B(sbrk0) { U; (void)sbrk(0); }

/* ---- threads ---- */
B(pthread_create) { U; pthread_t t; pthread_create(&t, NULL, thr, NULL); pthread_join(t, NULL); }
B(pthread_create_detached) { U; pthread_t t; pthread_attr_t a; pthread_attr_init(&a); pthread_attr_setdetachstate(&a, PTHREAD_CREATE_DETACHED); pthread_create(&t, &a, thr, NULL); pthread_attr_destroy(&a); }
B(pthread_getattr_np) { U; pthread_attr_t a; pthread_getattr_np(pthread_self(), &a); pthread_attr_destroy(&a); }
B(pthread_mutex) { U; static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER; pthread_mutex_lock(&m); pthread_mutex_unlock(&m); }
B(pthread_cond_signal) { U; static pthread_cond_t c = PTHREAD_COND_INITIALIZER; pthread_cond_signal(&c); pthread_cond_broadcast(&c); }
B(pthread_cond_timedwait) { U; static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER; static pthread_cond_t c = PTHREAD_COND_INITIALIZER; struct timespec t = {0, 0}; pthread_mutex_lock(&m); pthread_cond_timedwait(&c, &m, &t); pthread_mutex_unlock(&m); }
B(pthread_once) { U; static pthread_once_t o = PTHREAD_ONCE_INIT; pthread_once(&o, (void (*)(void))tzset); }
B(pthread_key_create) { U; pthread_key_t k; pthread_key_create(&k, NULL); pthread_setspecific(k, &k); }
B(pthread_setname_np) { U; pthread_setname_np(pthread_self(), "sweep"); }
B(pthread_getname_np) { U; char b[16]; pthread_getname_np(pthread_self(), b, sizeof b); }
B(pthread_setaffinity) { U; cpu_set_t c; pthread_getaffinity_np(pthread_self(), sizeof c, &c); pthread_setaffinity_np(pthread_self(), sizeof c, &c); }
B(sem_post_wait) { U; static sem_t s; sem_init(&s, 0, 0); sem_post(&s); sem_wait(&s); }
B(sem_timedwait) { U; static sem_t s; sem_init(&s, 0, 0); struct timespec t = {0, 0}; sem_timedwait(&s, &t); }
B(rwlock) { U; static pthread_rwlock_t r = PTHREAD_RWLOCK_INITIALIZER; pthread_rwlock_rdlock(&r); pthread_rwlock_unlock(&r); }
B(pthread_barrier) { U; pthread_barrier_t b; pthread_barrier_init(&b, NULL, 1); pthread_barrier_wait(&b); pthread_barrier_destroy(&b); }

/* ---- stdio, locale, user and host databases, loader ---- */
B(printf_stdout) { printf("sweep %d\n", i); fflush(stdout); }
B(puts) { U; puts("sweep"); fflush(stdout); }
B(fprintf_stderr) { U; fprintf(stderr, "sweep\n"); }
B(perror) { U; errno = ENOENT; perror("sweep"); }
B(getline_stdin) { U; char *l = NULL; size_t n = 0; (void)getline(&l, &n, stdin); free(l); }
B(setvbuf) { U; setvbuf(stdout, NULL, _IOFBF, 4096); }
B(setlocale_c) { U; setlocale(LC_ALL, "C"); }
B(setlocale_env) { U; setlocale(LC_ALL, ""); }
B(strerror) { U; (void)strerror(ENOENT); }
B(getpwuid) { U; (void)getpwuid(getuid()); }
B(getpwnam) { U; (void)getpwnam("root"); }
B(getgrgid) { U; (void)getgrgid(0); }
B(getgrouplist) { U; gid_t g[64]; int n = 64; getgrouplist("root", 0, g, &n); }
B(getaddrinfo_numeric) { U; struct addrinfo h = {.ai_flags = AI_NUMERICHOST, .ai_socktype = SOCK_STREAM}, *r; if (!getaddrinfo("127.0.0.1", NULL, &h, &r)) freeaddrinfo(r); }
B(getaddrinfo_localhost) { U; struct addrinfo h = {.ai_socktype = SOCK_STREAM}, *r; if (!getaddrinfo("localhost", NULL, &h, &r)) freeaddrinfo(r); }
B(getnameinfo_numeric) { U; struct sockaddr_in a = {.sin_family = AF_INET, .sin_addr.s_addr = htonl(INADDR_LOOPBACK)}; char h[64]; getnameinfo((struct sockaddr *)&a, sizeof a, h, sizeof h, NULL, 0, NI_NUMERICHOST); }
B(getservbyname) { U; (void)getservbyname("ssh", "tcp"); }
B(syslog) { U; openlog("sweep", LOG_NDELAY, LOG_USER); closelog(); }
B(dlopen) { U; void *h = dlopen("libm.so.6", RTLD_NOW); if (h) dlclose(h); }
B(dlsym_default) { U; (void)dlsym(RTLD_DEFAULT, "printf"); }

struct probe {
    const char *name;
    void (*body)(int);
    void (*prep)(int);
    int once;
};
#define E(nm) {#nm, b_##nm, NULL, 0}
#define EP(nm, p) {#nm, b_##nm, r_##p, 0}
#define E1(nm) {#nm, b_##nm, NULL, 1}
#define E1P(nm, p) {#nm, b_##nm, r_##p, 1}
static const struct probe probes[] = {
    E(time), E(gettimeofday), E(clock_gettime_realtime), E(clock_gettime_monotonic), E(clock_gettime_boottime),
    E(clock_gettime_coarse), E(clock_gettime_tai), E(clock_gettime_process_cputime),
    E(clock_gettime_thread_cputime), E(clock_getres), E(clock), E(times), E(nanosleep), E(clock_nanosleep),
    E(usleep), E(sleep0), E(localtime), E(localtime_r), E(mktime), E(tzset), E(strftime),
    EP(open, close_file), EP(open_creat, close_file), EP(open64, close_file), EP(openat_cwd, close_file),
    EP(openat_dir, dirfd), EP(creat, close_file), E(fopen), E(fopen_read), E(fopen_write),
    EP(close, file), EP(dup, file), EP(dup2, file), EP(dup3, file), EP(fcntl_dupfd, file), EP(fcntl_getfl, file),
    EP(fcntl_setfd, file), EP(fcntl_setlk, file), EP(fcntl_ofd_setlk, file), EP(flock, file), EP(lockf, file),
    E(pipe), E(pipe2), EP(read, file), EP(write, file), EP(pread, file), EP(pread64, file), EP(pwrite, file),
    EP(readv, file), EP(writev, file), EP(preadv, file), EP(pwritev, file), EP(preadv2, file), EP(pwritev2, file),
    EP(lseek, file), EP(lseek64, file), EP(fsync, file), EP(fdatasync, file), EP(syncfs, file),
    EP(ftruncate, file), E(truncate), EP(fallocate, file), EP(posix_fallocate, file), EP(posix_fadvise, file),
    EP(readahead, file), EP(sendfile, file), EP(copy_file_range, file), EP(splice, splice), EP(isatty, file),
    EP(tcgetattr, file), EP(ioctl_fionread, file), EP(fstat, file), EP(fstat64, file), E(stat), E(stat64),
    E(lstat), E(lstat64), E(fstatat), EP(fstatat_empty_path, file), E(fstatat64), E(statx), E(statfs),
    EP(fstatfs, file), E(statvfs), EP(fstatvfs, file), E(access), E(faccessat), E(faccessat_eaccess),
    E(euidaccess), E(readlink), E(readlinkat), E(realpath), E(getcwd), E(get_current_dir_name), E(chdir),
    EP(fchdir, fchdir), E(mkdir), EP(rmdir, rmdir), EP(unlink, mkfile), EP(unlinkat, mkfile), EP(remove, mkfile),
    EP(rename, mkfile), EP(renameat, mkfile), EP(renameat2, mkfile), EP(link, mkfile), EP(linkat, mkfile),
    E(symlink), E(symlinkat), E(mkfifo), E(mknod), E(chmod), EP(fchmod, file), E(fchmodat), E(chown),
    EP(fchown, file), E(lchown), E(fchownat), E(utime), E(utimes), E(utimensat), EP(futimens, file),
    EP(futimes, file), E(lutimes), E(umask), E(mkstemp), E(mkdtemp), E(tmpfile), E(opendir), E(readdir),
    E(scandir), E(fdopendir), E(close_range), E(closefrom), E(memfd_create), E(sync),
    EP(poll, pipe_ready), EP(ppoll, pipe_ready), EP(select, pipe_ready), EP(pselect, pipe_ready),
    E(epoll_create), E(epoll_create1), EP(epoll_ctl, epoll), EP(epoll_wait, epoll), EP(epoll_pwait, epoll),
    EP(epoll_pwait2, epoll), E(eventfd), EP(eventfd_write, efd), EP(eventfd_read, efd), E(timerfd), E(signalfd),
    E(inotify_init), E(inotify_init1),
    E(socket), E(socket_inet), E(socketpair), EP(accept, listener), EP(accept4, listener), E(bind_listen),
    E(connect_inet), EP(getsockname, pair), EP(getpeername, pair), EP(getsockopt, pair), EP(setsockopt, pair),
    E(shutdown), EP(send, pair), EP(recv, pair), EP(sendto, pair), EP(recvfrom, pair), EP(sendmsg, pair),
    EP(recvmsg, pair), EP(sendmmsg, pair), EP(recvmmsg, pair),
    E(sigprocmask), E(pthread_sigmask), E(sigprocmask_all), E(sigaction), E(signal), E(sigaltstack),
    E(sigpending), EP(raise, handler), EP(kill, handler), E(killpg), EP(pthread_kill, handler),
    EP(sigqueue, handler), EP(sigtimedwait, blocked), EP(sigwaitinfo, blocked), EP(sigwait, blocked),
    EP(sigsuspend, blocked), E(alarm), E(setitimer), E(getitimer), E(timer_create),
    EP(fork, reap), EP(vfork, reap), EP(clone, reap), EP(posix_spawn, reap), EP(posix_spawnp, reap), E(system),
    E(popen), EP(wait, child), EP(waitpid, child), EP(wait3, child), EP(wait4, child), EP(waitid, child),
    E1(execv), E1(execve), E1(execvp), E1(execl), E1(execlp), E1(fexecve), E1(exit), E1(exit_buffered),
    E1(_exit), E1(abort), E1(return_from_main),
    E(getpid), E(getppid), E(gettid), E(getuid), E(getresuid), E(getgroups), E(setuid_same), E(setgid_same),
    E(setresuid_keep), E(setreuid_keep), E(getpgrp), E(setpgid), E(getrlimit), E(setrlimit), E(prlimit),
    E(getrusage), E(getpriority), E(nice0), E(sched_yield), E(sched_getaffinity), E(sched_getcpu),
    E(sched_getparam), E(sysconf_nprocessors_onln), E(sysconf_nprocessors_conf), E(get_nprocs),
    E(sysconf_pagesize), E(sysconf_open_max), E(sysconf_clk_tck), E(sysconf_phys_pages), E(getdtablesize),
    E(sysinfo), E(getloadavg), E(uname), E(gethostname), E(getdomainname), E(prctl_get_name),
    E(prctl_no_new_privs), E(getrandom), E(getentropy), E(arc4random), E(arc4random_buf), E(rand),
    E(getauxval), E(getenv), E(secure_getenv), E(getlogin), E(ttyname), E(pidfd_open),
    E(malloc_small), EP(malloc_large, large), EP(free_large, alloc_large), E(calloc), E(realloc_grow),
    E(posix_memalign), E(aligned_alloc), E(valloc), E(malloc_many), E(strdup), E(mmap_anon), EP(mmap_file, file),
    EP(munmap, map), EP(mprotect, map), EP(mremap, map), EP(madvise, map), EP(posix_madvise, map), EP(mlock, map),
    EP(mincore, map), EP(msync, map), E(sbrk0),
    E(pthread_create), E(pthread_create_detached), E(pthread_getattr_np), E(pthread_mutex),
    E(pthread_cond_signal), E(pthread_cond_timedwait), E(pthread_once), E(pthread_key_create),
    E(pthread_setname_np), E(pthread_getname_np), E(pthread_setaffinity), E(sem_post_wait), E(sem_timedwait),
    E(rwlock), E(pthread_barrier),
    E(printf_stdout), E(puts), E(fprintf_stderr), E(perror), E(getline_stdin), E(setvbuf), E(setlocale_c),
    E(setlocale_env), E(strerror), E(getpwuid), E(getpwnam), E(getgrgid), E(getgrouplist),
    E(getaddrinfo_numeric), E(getaddrinfo_localhost), E(getnameinfo_numeric), E(getservbyname), E(syslog),
    E(dlopen), E(dlsym_default),
};

static void enosys_filter(const char *list)
{
    struct sock_filter f[80];
    unsigned n = 0, k;
    long nrs[32];
    unsigned c = 0;
    for (const char *q = list; *q && c < 32;) {
        nrs[c++] = strtol(q, (char **)&q, 10);
        if (*q == ',') q++;
    }
    f[n++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, arch));
    f[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, AUDIT_ARCH_X86_64, 1, 0);
    f[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    f[n++] = (struct sock_filter)BPF_STMT(BPF_LD | BPF_W | BPF_ABS, offsetof(struct seccomp_data, nr));
    for (k = 0; k < c; k++) {
        f[n++] = (struct sock_filter)BPF_JUMP(BPF_JMP | BPF_JEQ | BPF_K, (unsigned)nrs[k], 0, 1);
        f[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ERRNO | ENOSYS);
    }
    f[n++] = (struct sock_filter)BPF_STMT(BPF_RET | BPF_K, SECCOMP_RET_ALLOW);
    struct sock_fprog prog = {(unsigned short)n, f};
    if (prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) || prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog)) _exit(3);
}

int main(int argc, char **argv)
{
    size_t n = sizeof probes / sizeof probes[0];
    if (argc == 2 && strcmp(argv[1], "--list") == 0) {
        for (size_t k = 0; k < n; k++) printf("%s\n", probes[k].name);
        return 0;
    }
    if (argc != 2) return 2;
    for (size_t k = 0; k < n; k++) {
        const struct probe *p = &probes[k];
        if (strcmp(argv[1], p->name) != 0) continue;
        const char *en = getenv("SWEEP_ENOSYS");
        if (en) enosys_filter(en);
        if (p->prep) p->prep(0);
        mark(1);
        p->body(0);
        if (p->once) return 0; /* the window runs to exit or execve */
        mark(2);
        if (p->prep) p->prep(1);
        mark(3);
        p->body(1);
        mark(4);
        return 0;
    }
    return 2;
}
