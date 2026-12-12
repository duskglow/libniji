#!/usr/bin/env python3
"""Runs a product build in its own view of the tree, so its read watcher sees its opens only (D-X.191).

Usage: so_view.py <root> -- <command> [<arg>...]

The command runs in a new unprivileged user and mount namespace (the same uid and gid; exec leaves it no capability),
in which <root> is a read-only overlay of itself and <root>/target, its real directory, is bound back writable. The
read watcher the build starts (`tools/so_reads.py`) marks the view's directories, whose inodes only processes in this
namespace reach: the build and every child it starts. A test running beside it opens the real tree and is not seen.
A write the build makes in the tree outside target/ fails (EROFS) instead of going unseen.

When the view cannot be made (no user namespaces, no overlay, another mount that shows the tree outside the view, a
directory mounted inside the tree, a path the overlay options cannot name), it prints `so-view: none (<why>)` and runs
the command unchanged: its watcher then sees every process, and a reader beside it stops the store, never allows one.
The command sees NIJI_SO_VIEW=<root> only inside a view.
"""
import ctypes
import os
import sys
import tempfile

CLONE_NEWNS = 0x00020000
CLONE_NEWUSER = 0x10000000
MS_RDONLY = 0x1
MS_BIND = 0x1000
MS_REC = 0x4000
MS_PRIVATE = 1 << 18
MNT_DETACH = 0x2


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


def main():
    args = sys.argv[1:]
    if len(args) < 3 or args[1] != "--":
        print("usage: so_view.py <root> -- <command> [<arg>...]", file=sys.stderr)
        return 2
    root, cmd = args[0], args[2:]
    # A command named by path is opened before the view is made and run through that descriptor: from inside a new
    # user namespace, another process's /proc/<pid>/exe is refused (EACCES), and a path may not resolve the same there.
    image = None
    if "/" in cmd[0]:
        try:
            image = os.open(cmd[0], os.O_RDONLY | os.O_CLOEXEC)
        except OSError as e:
            print(f"so-view: {cmd[0]}: {e.strerror}", file=sys.stderr)
            return 127
    why = make_view(os.path.realpath(root))
    if why:
        print(f"so-view: none ({why}): the build's read watcher sees every process", flush=True)
        os.environ.pop("NIJI_SO_VIEW", None)
    else:
        os.environ["NIJI_SO_VIEW"] = root
    try:
        if image is None:
            os.execvp(cmd[0], cmd)
        os.execve(image, cmd, os.environ)
    except OSError as e:
        print(f"so-view: {cmd[0]}: {e.strerror}", file=sys.stderr)
        return 127


def make_view(real):
    """Makes the view in this process (to be inherited by the command it execs); None, or why it was not made. A view
    half made is undone, so the command runs either in the whole view or in the real tree."""
    for c in ":,\\":
        if c in real:
            return f"the tree path holds {c!r}, which overlay options cannot name"
    with open("/proc/self/mountinfo", encoding="utf-8", errors="surrogateescape") as f:
        why = refusal(real, f.read())
    if why:
        return why
    target = os.path.join(real, "target")
    os.makedirs(target, exist_ok=True)
    bind_target = not os.path.islink(target)
    empty = tempfile.mkdtemp(prefix="so-view-")
    libc = ctypes.CDLL(None, use_errno=True)
    libc.mount.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_ulong, ctypes.c_char_p]
    libc.umount2.argtypes = [ctypes.c_char_p, ctypes.c_int]

    def err(what):
        return f"{what}: {os.strerror(ctypes.get_errno())}"

    uid, gid = os.getuid(), os.getgid()
    try:
        if libc.unshare(CLONE_NEWUSER | CLONE_NEWNS) != 0:
            return err("unshare")
        try:
            for name, text in (("setgroups", "deny"), ("uid_map", f"{uid} {uid} 1"), ("gid_map", f"{gid} {gid} 1")):
                with open(f"/proc/self/{name}", "w") as f:
                    f.write(text)
        except OSError as e:
            # No way back to the old namespace, and without the maps the build would run as an unmapped user.
            sys.exit(f"so-view: /proc/self/{name}: {e.strerror} (inside a new user namespace: not run)")
        if libc.mount(None, b"/", None, MS_REC | MS_PRIVATE, None) != 0:
            return err("mount --make-rprivate /")
        # The real target directory, held across the overlay that hides it (opened in this namespace: a bind source
        # must be a mount of it).
        tfd = os.open(target, os.O_PATH | os.O_DIRECTORY) if bind_target else None
        # Two lower layers (the tree over an empty one): an overlay with no upper layer needs two. The empty layer is
        # a tmpfs of this namespace, detached once the overlay holds it, so the directory can go: a removed directory
        # as a layer would make the overlay's root list nothing.
        if libc.mount(b"tmpfs", empty.encode(), b"tmpfs", MS_RDONLY, b"size=4k,mode=0555") != 0:
            return err("mount tmpfs")
        opts = f"lowerdir={real}:{empty}".encode()
        r = libc.mount(b"overlay", real.encode(), b"overlay", MS_RDONLY, opts)
        why = err("mount overlay") if r != 0 else None
        libc.umount2(empty.encode(), MNT_DETACH)
        if why:
            return why
        if tfd is not None:
            r = libc.mount(f"/proc/self/fd/{tfd}".encode(), target.encode(), None, MS_BIND | MS_REC, None)
            os.close(tfd)
            if r != 0:
                why = err("bind target")
                libc.umount2(real.encode(), MNT_DETACH)
                return why
        return None
    except OSError as e:
        return f"{e.filename}: {e.strerror}"
    finally:
        try:
            os.rmdir(empty)
        except OSError:
            pass


if __name__ == "__main__":
    sys.exit(main())
