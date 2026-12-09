# RESOLVER-PERF: getaddrinfo_a request cost

Branch `task/resolver-perf`, head: see the hand-back (one code commit on 70c0bf170).

## What was measured (keke, Zen 1, loaded host; instructions are the deterministic measure)

Harness (scratch, not in the tree): a UDP DNS responder on 127.0.0.1:53 in an unprivileged
user+mount+net namespace (`unshare -r -m -n`), resolv.conf/nsswitch (`hosts: files dns`)/hosts bound
over the system's; the client makes N single-request `getaddrinfo_a(GAI_WAIT)` calls, each for a
distinct name (AF_UNSPEC, SOCK_STREAM; A and AAAA answered). Per request = (perf stat at N=2200 -
at N=200) / 2000, so start-up and the first worker thread cancel out. libniji runs the same binary
through the products' ld.so. Median of 5 runs.

| per request | glibc | libniji before | libniji after |
|---|---|---|---|
| instructions:u (cache on) | 30.8k | 57.8k | 46.9k (-19%) |
| instructions:u (NIJI_NSCACHE=0) | | 54.4k | 43.4k (-20%) |
| instructions:k (cache on) | 237.5k | 209.6k | 209.1k |
| instructions:k (NIJI_NSCACHE=0) | | 218.7k | 217.7k |
| CPU us (getrusage, under perf, loaded host) | 534-542 | 374 | 369 |

The premise's CPU gap (77-102 us vs 62-89 us) did not reproduce in CPU time on this host: libniji
uses less CPU per async request than the reference here (the reference spends more in the kernel).
The real gap is user-space instructions: plain sync getaddrinfo was 51-56k vs 21k.

## Where libniji's user instructions went (before; profile of sync getaddrinfo, cache off)

memset 14% (per lookup about 171 KB zeroed: three 32 KiB netlink buffers, the 64 KiB UDP receive
buffer, about 2.7 4 KiB `read_file` chunks), memcpy 11% (GaiConf::load moving 1600-byte tables 15
times, nss Config moves of 1568 bytes about 5 times), rust_alloc 10%, GaiConf::load decode 8%.
Callers were found with gdb breakpoints on niji_machine_fill/copy_avx2 (no LBR on Zen 1; the asm
has no unwind info for perf's dwarf call graphs).

## Done (results unchanged)

- `netlink::transact`: a single-answer transaction (route: two per sorted lookup) starts at 1 KiB;
  the existing MSG_PEEK|MSG_TRUNC step grows it to the exact size. Dumps keep 32 KiB (the kernel
  sizes dump batches from the receive length).
- `GaiConf`: a `default` flag set when the held policy equals `Policy::DEFAULT`; `load` then
  returns the const without decoding/moving tables.

## Not done, next candidates (each measured share above)

- The 64 KiB zeroed UDP receive buffer per exchange (~2.8k instr). A smaller buffer can lose an
  oversized datagram (results change); exact options cost a syscall per response (MSG_PEEK|MSG_TRUNC
  or FIONREAD), or need a buffer reused across lookups. Needs counts and timing to decide.
- The netlink address dump's 32 KiB (one per lookup) and the nss `Config` moves (~7 KB/lookup).
- rust_alloc share (many small TryVec allocations in `dns::host::read`, nscache key).
- A saturation-register record for this row (the register is generated from records/).

Plants: `handoff/RESOLVER-PERF-plants.txt` (3 of 3 caught). Gate: `resolver-perf-gate` failed
because my counts job rebuilt the role's products while it ran ("the products are missing"); it is
superseded by `resolver-perf-gate-2`. Do not run a products build in the role during a gate.
