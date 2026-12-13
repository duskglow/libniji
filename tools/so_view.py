#!/usr/bin/env python3
"""Runs a product build in its own view of the tree, so its read watcher sees its opens only (D-X.191).

Usage: so_view.py <root> -- <command> [<arg>...]

A child of this process makes the view and runs the command in it: a new unprivileged user and mount namespace (the
same uid and gid; exec leaves it no capability), in which <root> is a read-only overlay of itself and <root>/target,
its real directory, is bound back writable. The read watcher the build starts (`tools/so_reads.py`) marks the view's
directories, whose inodes only processes in this namespace reach: the build and every child it starts. A test running
beside it opens the real tree and is not seen. A write the build makes in the tree outside target/ fails (EROFS)
instead of going unseen. This process waits, passes SIGINT, SIGTERM, SIGHUP and SIGQUIT on, and ends as the command
ended (its exit status, or the same signal); the command is killed if this process dies.

When the view cannot be made, this process never leaves its own namespaces: a refusal before any namespace (another
mount that shows the tree outside the view, a directory mounted inside the tree, a path the overlay options cannot
name) or a failed step in the child (no user namespace, no overlay in it, a mount refused; the child and its
namespaces end with it) prints `so-view: none (<why>)` and this process execs the command itself, in the real tree, as
if it were run without this script. Its watcher then sees every process, and a reader beside it stops the store, never
allows one. The command sees NIJI_SO_VIEW=<root> only inside a view.
"""
import ctypes
import os
import resource
import signal
import sys
import tempfile

CLONE_NEWNS = 0x00020000
CLONE_NEWUSER = 0x10000000
MS_RDONLY = 0x1
MS_BIND = 0x1000
MS_REC = 0x4000
MS_PRIVATE = 1 << 18
MNT_DETACH = 0x2
PR_SET_PDEATHSIG = 1
VIEW_ENV = "NIJI_SO_VIEW"
# The view's file system type (a test names one that does not exist, to fail the view inside its new namespace).
OVERLAY = b"overlay"


def unescape(field):
    """A mountinfo path: octal escapes for space, tab, newline and backslash."""
    out, i = bytearray(), 0
    b = field.encode("utf-8", "surrogateescape")
    while i < len(b):
        if b[i : i + 1] == b"\\" and i + 4 <= len(b) and b[i + 1 : i + 4].isdigit():
            out.append(int(b[i + 1 : i + 4], 8))
            i += 4
        else:
            out.append(b[i])
            i += 1
    return out.decode("utf-8", "surrogateescape")


def within(p, base):
    return p == base or p.startswith(base.rstrip("/") + "/")


def refusal(real, mountinfo):
    """Why the view of the tree at `real` (a real path) would not hold, or None: every route to the tree's files must
    go through the one mount the overlay covers, and no other file system may be mounted inside the tree."""
    rows = []
    for line in mountinfo.splitlines():
        f = line.split()
        if len(f) >= 5:
            rows.append((f[2], unescape(f[3]), unescape(f[4])))
    host = max((r for r in rows if within(real, r[2])), key=lambda r: len(r[2]), default=None)
    if host is None:
        return f"no mount holds {real}"
    rel = os.path.relpath(real, host[2])
    tree = host[1] if rel == "." else os.path.join(host[1], rel)
    target = os.path.join(real, "target")
    for dev, root, point in rows:
        if (dev, root, point) == host:
            continue
        if within(point, real) and not within(point, target):
            return f"{point} is a mount inside the tree"
        if dev == host[0] and (within(tree, root) or within(root, tree)) and not within(root, os.path.join(tree, "target")):
            return f"the tree is also reachable through the mount at {point}"
    return None


def main(argv):
    if len(argv) < 3 or argv[1] != "--":
        print("usage: so_view.py <root> -- <command> [<arg>...]", file=sys.stderr)
        return 2
    root, cmd = argv[0], argv[2:]
    # A command named by path is opened before the view is made and run through that descriptor: from inside a new
    # user namespace, another process's /proc/<pid>/exe is refused (EACCES), and a path may not resolve the same there.
    image = None
    if "/" in cmd[0]:
        try:
            image = os.open(cmd[0], os.O_RDONLY | os.O_CLOEXEC)
        except OSError as e:
            print(f"so-view: {cmd[0]}: {e.strerror}", file=sys.stderr)
            return 127
    real = os.path.realpath(root)
    why = refused(real)
    if why is None:
        why, pid = start_in_view(real, root, image, cmd)
        if pid is not None:
            return wait_for(pid)
    print(f"so-view: none ({why}): the build runs in the real tree; its read watcher sees every process", flush=True)
    os.environ.pop(VIEW_ENV, None)
    return run(image, cmd)


def run(image, cmd):
    """Execs the command (through `image` when it was named by path); returns 127 only if that fails."""
    try:
        if image is None:
            os.execvp(cmd[0], cmd)
        os.execve(image, cmd, os.environ)
    except OSError as e:
        print(f"so-view: {cmd[0]}: {e.strerror}", file=sys.stderr, flush=True)
        return 127


def refused(real):
    """Why no view of the tree at `real` is tried (checked here, before any namespace), or None."""
    for c in ":,\\":
        if c in real:
            return f"the tree path holds {c!r}, which overlay options cannot name"
    with open("/proc/self/mountinfo", encoding="utf-8", errors="surrogateescape") as f:
        return refusal(real, f.read())


def start_in_view(real, root, image, cmd):
    """Forks a child that makes the view and runs the command in it: (None, its pid) once the command runs there, or
    (why, None) when the view was not made (the child has ended; this process is still in its own namespaces)."""
    r, w = os.pipe()  # close-on-exec: the command's exec closes the child's end with nothing written
    sys.stdout.flush()
    sys.stderr.flush()
    parent = os.getpid()
    pid = os.fork()
    if pid == 0:
        # The child never returns: it execs the command in the view, or writes why not and ends.
        try:
            os.close(r)
            why = make_view(real)
            # Set after the namespace is made (making it clears the setting); exec keeps it.
            if why is None and libc().prctl(PR_SET_PDEATHSIG, signal.SIGKILL, 0, 0, 0) != 0:
                why = f"prctl PR_SET_PDEATHSIG: {os.strerror(ctypes.get_errno())}"
            if why is None:
                if os.getppid() != parent:
                    os._exit(127)
                os.environ[VIEW_ENV] = root
                if image is None:
                    os.execvp(cmd[0], cmd)
                os.execve(image, cmd, os.environ)
        except BaseException as e:
            why = f"{type(e).__name__}: {e}"
        try:
            os.write(w, why.encode("utf-8", "replace"))
        finally:
            os._exit(127)
    os.close(w)
    with os.fdopen(r, "rb") as f:
        why = f.read()
    if not why:
        return None, pid
    os.waitpid(pid, 0)
    return why.decode("utf-8", "replace"), None


def wait_for(pid):
    """Waits for the command in the view, passing the usual stop signals on, and ends as it ended."""
    stops = (signal.SIGINT, signal.SIGTERM, signal.SIGHUP, signal.SIGQUIT)
    for s in stops:
        signal.signal(s, lambda n, _frame: os.kill(pid, n))
    _, status = os.waitpid(pid, 0)
    for s in stops:
        signal.signal(s, signal.SIG_DFL)
    code = os.waitstatus_to_exitcode(status)
    if code >= 0:
        return code
    # The same signal ends this process (no core dump of its own).
    resource.setrlimit(resource.RLIMIT_CORE, (0, resource.getrlimit(resource.RLIMIT_CORE)[1]))
    if -code not in (signal.SIGKILL, signal.SIGSTOP):  # these two cannot be caught: their action is always SIG_DFL
        signal.signal(-code, signal.SIG_DFL)
    os.kill(os.getpid(), -code)
    return 128 - code


def libc():
    lib = ctypes.CDLL(None, use_errno=True)
    lib.mount.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_char_p]
    lib.umount2.argtypes = [ctypes.c_char_p, ctypes.c_int]
    lib.prctl.argtypes = [ctypes.c_int, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong, ctypes.c_ulong]
    return lib


def make_view(real):
    """Makes the view in this process, the child (to be inherited by the command it execs); None, or why it was not
    made. Only the child calls it: what it made (a new namespace, mounts) ends with the child when it fails."""
    target = os.path.join(real, "target")
    os.makedirs(target, exist_ok=True)
    bind_target = not os.path.islink(target)
    empty = tempfile.mkdtemp(prefix="so-view-")
    lib = libc()

    def err(what):
        return f"{what}: {os.strerror(ctypes.get_errno())}"

    uid, gid = os.getuid(), os.getgid()
    try:
        if lib.unshare(CLONE_NEWUSER | CLONE_NEWNS) != 0:
            return err("unshare")
        for name, text in (("setgroups", "deny"), ("uid_map", f"{uid} {uid} 1"), ("gid_map", f"{gid} {gid} 1")):
            with open(f"/proc/self/{name}", "w") as f:
                f.write(text)
        if lib.mount(None, b"/", None, MS_REC | MS_PRIVATE, None) != 0:
            return err("mount --make-rprivate /")
        # The real target directory, held across the overlay that hides it (opened in this namespace: a bind source
        # must be a mount of it).
        tfd = os.open(target, os.O_PATH | os.O_DIRECTORY) if bind_target else None
        # Two lower layers (the tree over an empty one): an overlay with no upper layer needs two. The empty layer is
        # a tmpfs of this namespace, detached once the overlay holds it, so the directory can go: a removed directory
        # as a layer would make the overlay's root list nothing.
        if lib.mount(b"tmpfs", empty.encode(), b"tmpfs", MS_RDONLY, b"size=4k,mode=0555") != 0:
            return err("mount tmpfs")
        opts = f"lowerdir={real}:{empty}".encode()
        r = lib.mount(b"overlay", real.encode(), OVERLAY, MS_RDONLY, opts)
        why = err("mount overlay") if r != 0 else None
        lib.umount2(empty.encode(), MNT_DETACH)
        if why:
            return why
        if tfd is not None:
            r = lib.mount(f"/proc/self/fd/{tfd}".encode(), target.encode(), None, MS_BIND | MS_REC, None)
            os.close(tfd)
            if r != 0:
                return err("bind target")
        return None
    except OSError as e:
        return f"{e.filename}: {e.strerror}"
    finally:
        try:
            os.rmdir(empty)
        except OSError:
            pass


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
