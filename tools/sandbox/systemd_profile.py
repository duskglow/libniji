#!/usr/bin/env python3
"""Write a tools/sandbox profile for one systemd system-call group, expanded.

    systemd-analyze syscall-filter --no-pager | tools/sandbox/systemd_profile.py @system-service > PROFILE

The input is systemd's own published listing of its groups (each `@group` line, then its members, nested groups
by name). The output allows every call of the group after expanding nested groups; the action is systemd's
default for SystemCallFilter= without SystemCallErrorNumber=: the process is killed (SIGSYS).
"""
import re
import subprocess
import sys


def parse(text):
    groups, cur = {}, None
    for raw in text.splitlines():
        line = re.sub(r"\x1b\[[0-9;]*m", "", raw).strip()
        if not line or line.startswith("#"):
            continue
        if not raw.startswith((" ", "\t")) and line.startswith("@"):
            cur = groups.setdefault(line, [])
        elif cur is not None:
            cur.append(line)
    return groups


def expand(groups, name, seen=None):
    seen = set() if seen is None else seen
    out = set()
    for m in groups.get(name, []):
        if m.startswith("@"):
            if m not in seen:
                seen.add(m)
                out |= expand(groups, m, seen)
        else:
            out.add(m)
    return out


def main():
    want = sys.argv[1] if len(sys.argv) > 1 else "@system-service"
    groups = parse(sys.stdin.read())
    if want not in groups:
        sys.exit(f"systemd_profile: no group {want} in the input")
    calls = sorted(expand(groups, want))
    try:
        ver = subprocess.run(["systemd-analyze", "--version"], capture_output=True, text=True).stdout.split("\n")[0]
    except OSError:
        ver = "unknown"
    print(f"# systemd SystemCallFilter={want}, expanded (written by tools/sandbox/systemd_profile.py)")
    print(f"# Source: `systemd-analyze syscall-filter` of {ver}; systemd.exec(5), SystemCallFilter=.")
    print("# Action: systemd kills a process that makes a call outside the filter (no SystemCallErrorNumber=).")
    print("action kill")
    for i in range(0, len(calls), 8):
        print("allow " + " ".join(calls[i:i + 8]))


if __name__ == "__main__":
    main()
