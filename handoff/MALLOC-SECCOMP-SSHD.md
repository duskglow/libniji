# MALLOC-SECCOMP-SSHD: malloc inside OpenSSH's preauth seccomp sandbox

Branch `task/malloc-seccomp-sshd` (from `next` at 4695df006). Report: `handoff/reports/MALLOC-SECCOMP-SSHD.json`.

## The refused call

OpenSSH 10.0p1 `sandbox-seccomp-filter.c` (read from the Debian source package, local mirror):
`SC_MMAP(__NR_mmap)` = `SC_DENY_UNLESS_ARG_MASK(_nr, 3, MAP_PRIVATE|MAP_ANONYMOUS|MAP_FIXED|MAP_FIXED_NOREPLACE, EINVAL)`
then `SC_ALLOW_ARG_MASK(_nr, 2, PROT_READ|PROT_WRITE|PROT_NONE)`. Every libniji heap mapping carried
`MAP_NORESERVE` (0x4000), so `mmap` failed with `EINVAL` at the first heap growth in sshd-auth and `malloc`
returned NULL. Anything not listed is `SECCOMP_RET_KILL`: `mbind`, `prlimit64`, `get_mempolicy` among them, so on a
multi-node machine the heap's node preference killed the process (SIGSYS) at the first mapping.

Reproduced on a copy of Aqours' image (kanon): "assemble_algorithms: macs: memory allocation failed [preauth]",
preauth child exit 255. Probe: the oracle program linked against the host's glibc 2.39 passes under the same filter
and maps with `MAP_PRIVATE|MAP_ANONYMOUS` only, with no `mbind`.

## Decisions in force

- D-3.27 (plan/07-decisions/s03-memory-allocation.md): `map_plain` (cold) retries an `EINVAL` mapping without
  `MAP_NORESERVE`. Success sets `PLAIN`, and from then on `prefer_node` skips `mbind` and `address_limit` answers
  None (no `prlimit64`). `PLAIN` is declared in `crates/libc-so/startup-state.list`: the first allocation reads it.
  Without that entry the `.data1+.bss` data bin went 1289 bytes over its budget (WINDOW-BIN-BYTES).
- Each later mapping still tries `MAP_NORESERVE` first. That costs one refused call per new mapping inside such a
  sandbox and none anywhere else, and it keeps the hot mapping paths' shape.

## Open questions (rulings asked in the hand-back)

- Drop the node preference (`mbind`) altogether? A filter that allows `MAP_NORESERVE` but kills `mbind` on a
  multi-node host is still not covered. Stock makes no `mbind` call, and first touch already places a shard's slabs
  on the node of the thread that takes them.
- `thread.rs` stacks and `nscache.rs` also map with `MAP_NORESERVE` (not heap paths; a refusal there degrades or
  fails `pthread_create`, never `malloc`).

## Tests and plants

- `heap_meta_products::the_heap_grows_under_the_openssh_preauth_filter` runs oracle `heap_address_space.c sshd`
  (the issue-21 steps plus large, aligned, zeroed and resized blocks under the filter). On two nodes it runs again
  with a move to the other node halfway through.
- Plants: `handoff/MALLOC-SECCOMP-SSHD/plants.txt`. Run them on a two-node host; the two guard plants are reached
  only with NUMA placement on.

## Not to redo

- The VM harness copy lives in kanon:/var/tmp/claude-mss (removed at the end). It copies Yohane's `sshdbg.sh`
  with our own directory and SSHPORT 10522. Patch images with debugfs on an extracted root partition (offset
  257 MiB, 3838 MiB).
- Use Debian-layout products for an image (`NIJI_PREFIX=/ NIJI_LIBDIR=usr/lib/x86_64-linux-gnu cargo xtask so`).
  A dev-layout `ld.so` cannot find `libc.so.6` in the image, and init panics.

## Exact next step

Jobs on keke: gate (green), plants2 (3 CAUGHT; no-mark folded), startup (pending at hand-back). NOT RUN: the no-mark
plant alone (`cargo xtask plants handoff/MALLOC-SECCOMP-SSHD/plants-no-mark.txt`, two-node host). Startup:
startup (`cargo xtask test` plus the full-profile hot_text_products). If plants3 is not CAUGHT, look at its `.so.log`
first: a plant that leaves PLAIN with no reachable `true` store breaks the build, not the test. Then the ruling on
dropping `mbind` (report json).
