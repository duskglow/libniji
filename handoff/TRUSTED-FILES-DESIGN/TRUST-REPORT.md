# TRUST-REPORT: TF-2 of TRUSTED-FILES-DESIGN

Id: TRUST-REPORT
Kind: code
Size: S
Stacks-on: TRUST-VERDICT
Premise: docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253 proposed; owner rulings R1-R6 in its section 8 decide whether this story runs as written). Design section: 5.
Clean room: kernel interfaces from their documentation only; no other C library as reference.

## The change

The report of an Ignored verdict: one RFC 3164 datagram `<PRI>niji-trust[PID]: ignored FILE (REASON) for PROGRAM` (capped, no file contents), private SOCK_DGRAM|SOCK_CLOEXEC socket, sendto /dev/log with MSG_DONTWAIT|MSG_NOSIGNAL, no connect, no retry, no wait; usable from the loader (raw calls) and libc. Skipped when the Seccomp: line of /proc/thread-self/status is not 0 (D-11.11's reader). In-process: once per kind and identity. Unprivileged: O_CREAT|O_EXCL|O_NOFOLLOW 0600 marker /dev/shm/niji-trust-<euid>-<kind>-<hash>; EEXIST with this euid's 0600 marker = already reported; another owner's marker does not silence. Secure processes write no marker and print nothing. LD_DEBUG category `trust` (plain processes): the line on stderr. Priority per ruling R4 (recommended LOG_AUTHPRIV|LOG_CRIT). selftest-only hook for the socket path.

## Proof

20 processes on one bad file -> exactly one record; a new identity -> one more; squatted marker -> still reported; seccomp filter killing on socket -> exit 0, no record; set-group-ID program (tests/secure_env.rs style) -> no marker, no stderr.
Plants through `cargo xtask plants` on each new clause.

## Cost

None on the common path (runs only after an Ignored verdict); show the start rows unchanged.
