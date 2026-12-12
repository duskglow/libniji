#!/usr/bin/env python3
"""Write a tools/sandbox profile from a Docker (moby) seccomp profile JSON, as it applies to a default container.

    tools/sandbox/docker_profile.py default.json "<where the JSON came from>" > PROFILE

The JSON is Docker's published default profile (moby `profiles/seccomp/default.json`). A rule applies when its
`includes` allow it for x86_64 and for the capabilities a default container holds (Docker run reference, "Runtime
privilege and Linux capabilities"), and its `excludes` do not remove it. Rules that test arguments (personality,
clone flags, socket families) are taken as allowing the call for any argument: the profile is then more permissive
than Docker for those calls, never stricter.
"""
import json
import sys

DEFAULT_CAPS = {
    "CAP_AUDIT_WRITE", "CAP_CHOWN", "CAP_DAC_OVERRIDE", "CAP_FOWNER", "CAP_FSETID", "CAP_KILL", "CAP_MKNOD",
    "CAP_NET_BIND_SERVICE", "CAP_NET_RAW", "CAP_SETFCAP", "CAP_SETGID", "CAP_SETPCAP", "CAP_SETUID", "CAP_SYS_CHROOT",
}
ARCH = {"amd64", "x86_64", "SCMP_ARCH_X86_64"}


def applies(rule):
    inc, exc = rule.get("includes") or {}, rule.get("excludes") or {}
    if inc.get("arches") and not ARCH & set(inc["arches"]):
        return False
    if inc.get("caps") and not set(inc["caps"]) <= DEFAULT_CAPS:
        return False
    if exc.get("arches") and ARCH & set(exc["arches"]):
        return False
    if exc.get("caps") and set(exc["caps"]) & DEFAULT_CAPS:
        return False
    return True


def main():
    src = json.load(open(sys.argv[1]))
    where = sys.argv[2] if len(sys.argv) > 2 else sys.argv[1]
    if src.get("defaultAction") != "SCMP_ACT_ERRNO":
        sys.exit("docker_profile: expected defaultAction SCMP_ACT_ERRNO")
    allow, errno = set(), {}
    for rule in src.get("syscalls", []):
        if not applies(rule):
            continue
        names = rule.get("names") or [rule.get("name")]
        if rule["action"] == "SCMP_ACT_ALLOW":
            allow.update(names)
        elif rule["action"] == "SCMP_ACT_ERRNO":
            for n in names:
                errno[n] = rule.get("errnoRet", src.get("defaultErrnoRet", 1))
    allow -= set(errno)
    print("# Docker's default seccomp profile for a default container (written by tools/sandbox/docker_profile.py)")
    print(f"# Source: {where}")
    print("# Argument tests are dropped: those calls are allowed for every argument (more permissive than Docker).")
    print(f"action errno {src.get('defaultErrnoRet', 1)}")
    for n in sorted(set(errno.values())):
        print(f"errno {n} " + " ".join(sorted(k for k, v in errno.items() if v == n)))
    calls = sorted(allow)
    for i in range(0, len(calls), 8):
        print("allow " + " ".join(calls[i:i + 8]))


if __name__ == "__main__":
    main()
