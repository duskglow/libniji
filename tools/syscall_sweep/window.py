#!/usr/bin/env python3
"""Print one probe's traced windows with arguments (a companion to run.py, for reading a difference).

    tools/syscall_sweep/window.py DIR PROBE [SIDE ...]      SIDE: ref, niji (default both); DIR: run.py's --out

Prints the strace lines between the probe's first marker and the end of its last window, for run 0 of each side.
"""
import os
import sys


def main():
    out, probe = sys.argv[1], sys.argv[2]
    sides = sys.argv[3:] or ["ref", "niji"]
    for side in sides:
        path = os.path.join(out, "work", f"{probe}.{side}.0.trace")
        print(f"== {probe} {side}")
        inside = False
        with open(path, errors="replace") as h:
            for line in h:
                if '"@@SWEEP:1"' in line:
                    inside = True
                if inside:
                    print("  " + line.rstrip()[:160])
                if '"@@SWEEP:4"' in line:
                    break


if __name__ == "__main__":
    main()
