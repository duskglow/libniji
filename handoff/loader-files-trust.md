# LOADER-FILES-TRUST (TF-3), branch task/loader-files-trust-3

Stacks on task/loader-files-trust-2 (review CR-LOADER-FILES-TRUST-2-R1, 7 blocking, all fixed here).

State: the loader's cache and preload file read through `system_file`/`open_trusted` (openat non-blocking, fstat,
mmap, close; empty = absent, never reported; Ignored = absent + one record; a cache failing its parse = Malformed).
D-X.284 (extends D-X.254), differences row (no compat flag: trust boundary shared with D-X.253).

Done in this leg
- B1/B2/B3: `Who` (crates/trust) now takes the real user, the loader owner and the unmapped-owner probe as lazy
  closures; `owner_ok` asks root, then (not secure) real user, then the unmapped overflow owner (D-X.281), then the
  loader owner, each at most once. The two-pass retries in open_trusted and in time.rs `refused_zone_stands` are
  gone (time.rs keeps only `report_refused_zone`); `RootOnly::root_only()` replaces the exec_stack literal.
- B1/B2 tests: `cache_loader_owner_and_overflow_owner` (search_cache.rs, files_trust): loader owned by uid 7 via a bind
  mount over PT_INTERP, and the `ld.so PROGRAM` form (/proc/self/exe, separate copy, PT_INTERP stays root's); cache
  owner 7 used, 8 refused, root's loader admits no one else; nested user namespace showing an unmapped owner as the
  overflow ID used with no record; overflow ID mapped: refused. Skips (printed) when no such namespace.
- Plants: handoff/LOADER-FILES-TRUST-3-plants.txt, 10 plants, 10 CAUGHT, each by the test its msg names (the first
  leg's and LOADER-FILES-TRUST-2 plants files are gone; lft-secure-forgotten now names cache_secure_admits_root_only
  and was verified to be caught by it).
- B5/B6 records: D-X.284 cites D-X.281 and lists the probe order and size bounds; the differences row states the size
  bounds and the full owner rule.
- Notes: PT_INTERP constant, `aux` built once, `at` = `name`, named TRUST slots in state.rs, plan comment dropped.

Measured (shiki, perf stat -r 50, `env LD_LIBRARY_PATH=... prog`; base = merge base 5d20d9f5 built at its own path):
- plain dynamic start: user 397,255 -> 396,820 (-435); kernel 1,913,727 -> 1,933,690 (+20k, see below).
- dlopen of an absolute path (no search): user 585,222 -> 583,276 (-1,946).
- dlopen of libm.so.6 by name (searches): user 585,867 -> 584,193 (-1,674) (first leg: +213).
- The leg-1 +300 user per start is gone (now negative). The syscall sequence of the start is identical in both
  trees (39 calls after execve; only the preload open gains O_NOCTTY|O_NONBLOCK), faults 132 -> 131.
- Kernel instructions +1% (+20k) per start and +22k per dlopen are not explained by any call; the same +22k shows with
  the loader run as a command on one program, so it follows the products (layout: libc text mapping 4 KiB shorter),
  not the calls. Not resolved; INFORMATIONAL.

Gate loader-files-trust-3-gate2 and plants loader-files-trust-3-plants2 green on the final head (the first pair ran before a format-only commit).

Open / LOCAL: the argv[0]/LD_DEBUG read at dlopen time from the start's stack vectors (a program may have rewritten
them) is a follow-up (IMPROVEMENT). F8 (time.rs taking the per-process Who from auxv) is a later story (K2).
Nothing else to do.
