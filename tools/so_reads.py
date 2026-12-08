#!/usr/bin/env python3
"""The read watcher of `cargo xtask so` (PRODUCT-CACHE-KEY-INPUTS): which files of the tree a product build opens.

Usage: so_reads.py <root> <reads-file> <sync-dir>

It marks every directory of the tree (but `target/`, `fuzz/target/`, `.git` and `__pycache__`) and <sync-dir> with
an unprivileged fanotify inode mark (Linux 5.13 or later: FAN_REPORT_DFID_NAME, FAN_OPEN of the directory's
children), so it sees an open by any process: the build's tools, compilers and the trace's gdb and probes alike
(a ptrace-based trace cannot follow gdb's inferior). No ptrace, so the build runs at its usual speed.

Protocol (stdout, line by line, flushed): `ready` once every mark is in place; then `sync <name>` when it sees the
open of `<sync-dir>/<name>` (the kernel queues events in order, so every open before it has been written by then).
The reads file gets one line per distinct path, relative to <root>, written before the `sync` line that follows it:
`read <path>`; `unknown <name>` (an open in a directory that was not marked, such as one made after the start);
`overflow` (the kernel dropped events: the record is incomplete). It exits when its standard input closes (the
build ended) or on SIGTERM.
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
    """The directory's file handle as the kernel reports it in an event: type and bytes."""
    h = FileHandle()
    h.handle_bytes = HANDLE_MAX
    mount_id = ctypes.c_int()
    if libc.name_to_handle_at(AT_FDCWD, os.fsencode(path), ctypes.byref(h), ctypes.byref(mount_id), 0) != 0:
        raise OSError(ctypes.get_errno(), f"name_to_handle_at {path}: {os.strerror(ctypes.get_errno())}")
    return (h.handle_type, bytes(h.f_handle[: h.handle_bytes]))


def main():
    root, reads_path, sync_dir = sys.argv[1], sys.argv[2], sys.argv[3]
    libc = ctypes.CDLL(None, use_errno=True)
    libc.fanotify_mark.argtypes = [ctypes.c_int, ctypes.c_uint, ctypes.c_uint64, ctypes.c_int, ctypes.c_char_p]
    fan = libc.fanotify_init(FAN_CLASS_NOTIF | FAN_REPORT_FID | FAN_REPORT_DIR_FID | FAN_REPORT_NAME, os.O_RDONLY)
    if fan < 0:
        print(f"error fanotify_init: {os.strerror(ctypes.get_errno())}", flush=True)
        return 1
    dirs = {}
    stack = [""]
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
    if libc.fanotify_mark(fan, FAN_MARK_ADD, FAN_OPEN | FAN_EVENT_ON_CHILD, AT_FDCWD, os.fsencode(sync_dir)) != 0:
        print(f"error fanotify_mark {sync_dir}: {os.strerror(ctypes.get_errno())}", flush=True)
        return 1
    sync_handle = handle_of(libc, sync_dir)
    out = open(reads_path, "w", encoding="utf-8", errors="surrogateescape")
    seen = set()
    print("ready", flush=True)
    while True:
        ready, _, _ = select.select([fan, sys.stdin], [], [])
        if sys.stdin in ready and not os.read(sys.stdin.fileno(), 4096):
            return 0
        if fan not in ready:
            continue
        buf = os.read(fan, 1 << 16)
        lines, syncs = [], []
        off = 0
        while off + META.size <= len(buf):
            event_len, _, _, meta_len, mask, fd, _ = META.unpack_from(buf, off)
            if fd >= 0:
                os.close(fd)
            if mask & FAN_Q_OVERFLOW:
                lines.append("overflow")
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
                    if key == sync_handle:
                        syncs.append(name)
                    elif key in dirs:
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
        for s in syncs:
            print(f"sync {s}", flush=True)


if __name__ == "__main__":
    sys.exit(main())
