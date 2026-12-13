#!/usr/bin/env python3
"""Runs a script of the tree outside the product build's view of it (tools/so_view.py) and ends as it ended.

Usage: outside.py <script> [<arg>...]   (<script> relative to the root, one of so_view.py's OUTSIDE)

Run inside the view, where NIJI_SO_VIEW_OUTSIDE names this process's end of so_view.py's socket: so_view.py runs
the script from the real tree, in the namespaces it was started in, with this process's arguments, directory,
environment and standard input, output and error, and replies with how the script ended. tools/hottext/runner.sh runs
each trace through it, so a trace inside the view describes the same build as one without it. Stopped by a signal,
this process's end closes and so_view.py stops the script (SIGTERM).
"""
import json
import os
import signal
import socket
import sys

OUTSIDE_ENV = "NIJI_SO_VIEW_OUTSIDE"


def main(argv):
    if not argv:
        print("usage: outside.py <script> [<arg>...]", file=sys.stderr)
        return 2
    fd = os.environ.get(OUTSIDE_ENV, "")
    try:
        sock = socket.socket(fileno=int(fd))
        if sock.family != socket.AF_UNIX or sock.type != socket.SOCK_SEQPACKET:
            raise OSError(f"descriptor {fd} is no so_view.py socket")
    except (ValueError, OSError) as e:
        # Never run the script here instead: inside the view it would run in the wrong namespaces.
        print(f"outside.py: {OUTSIDE_ENV}={fd!r}: {e} (not run in tools/so_view.py's view?)", file=sys.stderr)
        return 125
    mine, theirs = socket.socketpair(socket.AF_UNIX, socket.SOCK_STREAM)
    req = json.dumps({"script": argv[0], "args": argv[1:], "cwd": os.getcwd(), "env": dict(os.environ)}).encode()
    socket.send_fds(sock, [req], [0, 1, 2, theirs.fileno()])
    theirs.close()
    sock.close()
    reply = b""
    while chunk := mine.recv(4096):
        reply += chunk
    word, _, arg = reply.decode("utf-8", "replace").partition(" ")
    if word == "exit" and arg.isdigit():
        return int(arg)
    if word == "signal" and arg.isdigit():
        # The same signal ends this process.
        n = int(arg)
        if n != signal.SIGKILL:
            signal.signal(n, signal.SIG_DFL)
        os.kill(os.getpid(), n)
        return 128 + n
    print(f"outside.py: {argv[0]}: so_view.py did not run it: {reply.decode('utf-8', 'replace') or 'no reply'}", file=sys.stderr)
    return 125


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
