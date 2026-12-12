# Sandbox: running programs under a server's system-call profile

Sandboxed servers run under a seccomp filter that kills a process, or fails its call, when it makes a system call
outside the filter's list: Docker's and containerd's default profile, systemd's `SystemCallFilter=`
(`@system-service`), OpenSSH's pre-authentication sandbox. A C library path that makes a call the profile does not
list can then break a program that works elsewhere. This directory runs libniji's tests under such profiles.

## seccomp_run.c

```
cc -O1 -o seccomp_run tools/sandbox/seccomp_run.c
cc -dM -E -include asm/unistd.h -x c /dev/null > nr.defs      # the kernel's x86_64 call numbers
seccomp_run --nr-defs nr.defs --profile tools/sandbox/profiles/docker-default.txt --mode kill -- PROGRAM ARGS...
```

Unprivileged: `PR_SET_NO_NEW_PRIVS`, then a seccomp filter (seccomp(2)); the filter holds for every thread and
child and survives exec. Modes for a call outside the profile:

| mode | the call | use |
|---|---|---|
| `real` (default) | the profile's own action (Docker: fails with `EPERM`; systemd: kills the process) | behaviour as deployed |
| `kill` | kills the process (SIGSYS, no core file) | tests: a new call is a failure where it is made |
| `log` | runs as if allowed, and is recorded | inventory: one run lists every call outside the profile |
| `log-errno` | fails as the profile's errno action makes it fail (`EPERM` for a profile that kills), and is recorded | the fallback paths |

The log modes use seccomp user notification (seccomp_unotify(2); Linux 5.5 or later for `log`): the launcher
supervises the program and, with `--report FILE`, appends one tab-separated line per distinct call, program and
calling object: `outside`, the call's name, its number, the count, the program (`/proc/PID/exe`), and the mapped
file holding the instruction pointer with the file offset (`addr2line -e FILE OFFSET` names the function).

`conformance/run.sh` runs every program under a prefix given in `CONF_SANDBOX` (the launcher, its options and
`--`); dynamic-link programs run under it on the reference and on libniji.

## Profiles

Text, one directive per line, `#` comments:

* `action kill` or `action errno N`: what the profile does with a call it does not list.
* `errno N name...`: these calls fail with errno N (Docker: `clone3` with `ENOSYS`, so the C library falls back).
* `allow name...`: these calls run. Names the host's numbers lack (other architectures' calls) are skipped.

| profile | from | regenerate |
|---|---|---|
| `profiles/docker-default.txt` | Docker's published default profile (moby `profiles/seccomp/default.json`), as it applies to a default container: x86_64, Docker's default capabilities | `docker_profile.py default.json "<source>"` |
| `profiles/systemd-system-service.txt` | systemd's `@system-service` group, nested groups expanded | `systemd-analyze syscall-filter --no-pager \| systemd_profile.py @system-service` |

Only the call lists are taken from those projects. The Docker profile drops argument tests (`personality`,
`clone` flags, socket families): those calls are allowed for every argument, so the profile is more permissive
than Docker's, never stricter.

## The standing tier

`crates/products/tests/image/sandbox_products.rs` runs a chosen set of conformance programs, static and dynamic, under each
profile in `kill` mode (`cargo xtask affected` selects it for every change that reaches `libc.a`, and for a change
of a profile or its expected calls). On a failure it runs them again in `log` mode
and names each call and the object making it.
