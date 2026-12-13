#!/usr/bin/env python3
"""The read watcher of `cargo xtask so`: which files of the tree a product build opens (D-X.191).

Usage: so_reads.py <root> <reads-file>

It marks every directory of the tree (but `target/`, `fuzz/target/`, `.git` and `__pycache__`) with an unprivileged
fanotify inode mark (Linux 5.13 or later: FAN_REPORT_DFID_NAME, FAN_OPEN of the directory and its children), so it
sees an open by any process that goes through those directories: the build's tools, compilers and the trace's gdb and
probes alike (a ptrace-based trace cannot follow gdb's inferior). No ptrace, so the build runs at its usual speed.
Marks are on the inodes of the tree as the watcher sees it: started inside the build's own view (`tools/so_view.py`,
a read-only overlay of the tree), it sees only the opens made through that view, the build's process tree; a process
outside the view opens other inodes (D-X.191).

Protocol: stdout says `ready` once every mark is in place. Each `sync <name>` line on standard input is answered on
stdout with `sync <name>` once every open before the request has been written: the watcher opens a file of <root> and
answers when it reads that open (the kernel queues events in order, and an unprivileged listener sees its own pid and
only its own, so the marker cannot be another process's open). The reads file gets one line per distinct path,
relative to <root>, written before the answer that follows it: `read <path>`; `unknown <name>` (an open in a directory
that was not marked, such as one made after the start); `overflow` (the kernel dropped events: the record is
incomplete). It exits when its standard input closes (the build ended) or on SIGTERM.
"""
import ctypes
import os
import select
import struct
import sys

FAN_CLASS_NOTIF = 0x0
FAN_REPORT_FID = 0x200
FAN_REPORT_DIR_FID = 0x400
FAN_REPORT_NAME = 0x800
FAN_OPEN = 0x20
FAN_Q_OVERFLOW = 0x4000
FAN_EVENT_ON_CHILD = 0x08000000
FAN_MARK_ADD = 0x1
AT_FDCWD = -100
AT_HANDLE_FID = 0x200
EOPNOTSUPP = 95
INFO_DFID_NAME = 2
META = struct.Struct("=IBBHQii")
INFO_HEADER = struct.Struct("=BBH")
HANDLE_MAX = 128


class FileHandle(ctypes.Structure):
    _fields_ = [("handle_bytes", ctypes.c_uint), ("handle_type", ctypes.c_int), ("f_handle", ctypes.c_ubyte * HANDLE_MAX)]


def outside(rel):
    """The directories no key covers and the build only writes: its output, git's data, Python's bytecode caches."""
    return rel in ("target", "fuzz/target", ".git") or rel.rsplit("/", 1)[-1] == "__pycache__"


def handle_of(libc, path):
    """The directory's file handle as the kernel reports it in an event: type and bytes. A file system whose handles
    cannot be opened again (an overlay) still names its objects for fanotify: AT_HANDLE_FID (Linux 6.5) asks for that."""
    for flags in (0, AT_HANDLE_FID):
        h = FileHandle()
        h.handle_bytes = HANDLE_MAX
        mount_id = ctypes.c_int()
        if libc.name_to_handle_at(AT_FDCWD, os.fsencode(path), ctypes.byref(h), ctypes.byref(mount_id), flags) == 0:
            return (h.handle_type, bytes(h.f_handle[: h.handle_bytes]))
        err = ctypes.get_errno()
        if err != EOPNOTSUPP:
            break
    raise OSError(err, f"name_to_handle_at {path}: {os.strerror(err)}")


def main():
    root, reads_path = sys.argv[1], sys.argv[2]
    libc = ctypes.CDLL(None, use_errno=True)
    libc.fanotify_mark.argtypes = [ctypes.c_int, ctypes.c_uint, ctypes.c_uint64, ctypes.c_int, ctypes.c_char_p]
    fan = libc.fanotify_init(FAN_CLASS_NOTIF | FAN_REPORT_FID | FAN_REPORT_DIR_FID | FAN_REPORT_NAME, os.O_RDONLY)
    if fan < 0:
        print(f"error fanotify_init: {os.strerror(ctypes.get_errno())}", flush=True)
        return 1
    dirs = {}
    # Each directory is marked before it is listed (an overlay's children listed first are not reported to a later
    # mark). The sync marker is the watcher's open of a regular file of the tree (no directory open is reported).
    marker, stack = None, [""]
    try:
        while stack:
            rel = stack.pop()
            path = os.path.join(root, rel) if rel else root
            if libc.fanotify_mark(fan, FAN_MARK_ADD, FAN_OPEN | FAN_EVENT_ON_CHILD, AT_FDCWD, os.fsencode(path)) != 0:
                print(f"error fanotify_mark {path}: {os.strerror(ctypes.get_errno())}", flush=True)
                return 1
            dirs[handle_of(libc, path)] = rel
            with os.scandir(path) as it:
                for e in it:
                    sub = f"{rel}/{e.name}" if rel else e.name
                    if e.is_dir(follow_symlinks=False) and not outside(sub):
                        stack.append(sub)
                    elif marker is None and e.is_file(follow_symlinks=False):
                        marker = e.path
        if marker is None:
            print(f"error no regular file in {root} to sync on", flush=True)
            return 1
    except OSError as e:
        print(f"error {e.strerror}: {e.filename or e}", flush=True)
        return 1
    me = os.getpid()
    out = open(reads_path, "w", encoding="utf-8", errors="surrogateescape")
    seen = set()
    # The sync requests read and not yet answered; the first one's marker open is in flight (one at a time, so the
    # kernel cannot merge two of them into one event).
    asked, pending_in = [], b""
    print("ready", flush=True)
    while True:
        ready, _, _ = select.select([fan, sys.stdin], [], [])
        if sys.stdin in ready:
            chunk = os.read(sys.stdin.fileno(), 4096)
            if not chunk:
                return 0
            pending_in += chunk
            *whole, pending_in = pending_in.split(b"\n")
            for w in whole:
                if w.startswith(b"sync "):
                    asked.append(w[5:].decode("utf-8", "surrogateescape"))
                    if len(asked) == 1:
                        os.close(os.open(marker, os.O_RDONLY))
        if fan not in ready:
            continue
        buf = os.read(fan, 1 << 16)
        lines, answers = [], 0
        off = 0
        while off + META.size <= len(buf):
            event_len, _, _, meta_len, mask, fd, pid = META.unpack_from(buf, off)
            if fd >= 0:
                os.close(fd)
            if mask & FAN_Q_OVERFLOW:
                lines.append("overflow")
            elif pid == me:
                # The watcher's only open after its marks: the marker of the oldest request, so everything queued
                # before it is in `lines`.
                answers += 1
                off += event_len
                continue
            pos = off + meta_len
            while pos + INFO_HEADER.size <= off + event_len:
                info_type, _, info_len = INFO_HEADER.unpack_from(buf, pos)
                if info_len == 0:
                    break
                if info_type == INFO_DFID_NAME:
                    # header, fsid (8 bytes), struct file_handle, the name (NUL-terminated)
                    hb, ht = struct.unpack_from("=Ii", buf, pos + 4 + 8)
                    hstart = pos + 4 + 8 + 8
                    key = (ht, bytes(buf[hstart : hstart + hb]))
                    name = bytes(buf[hstart + hb : pos + info_len]).split(b"\0", 1)[0].decode("utf-8", "surrogateescape")
                    if key in dirs:
                        rel = dirs[key]
                        path = f"{rel}/{name}" if rel else name
                        if path not in seen:
                            seen.add(path)
                            lines.append(f"read {path}")
                    elif ("?", name) not in seen:
                        seen.add(("?", name))
                        lines.append(f"unknown {name}")
                pos += info_len
            off += event_len
        if lines:
            out.write("".join(f"{l}\n" for l in lines))
            out.flush()
        for _ in range(answers):
            if asked:
                print(f"sync {asked.pop(0)}", flush=True)
                if asked:
                    os.close(os.open(marker, os.O_RDONLY))


if __name__ == "__main__":
    sys.exit(main())
