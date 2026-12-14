# LOADER-FILES-TRUST (TF-3), branch task/loader-files-trust

Done (leg 2): compiled and wired. The loader's preload file and cache read through `system_file`/`open_trusted`
(openat non-blocking, fstat, mmap, close; empty = absent, never reported; Ignored = absent + one record; a cache that
fails its parse = Malformed record). run() keeps the program name and, when the kernel started the program, the
PT_INTERP path (M2 loader owner). trust_open.tsv rows for entry.rs/image.rs removed. Tests: crates/ld/tests/search_cache.rs (mod files_trust)
(cache: 0666, 0664, owner 1, FIFO, directory, malformed, empty, missing; secure start with a user-owned cache;
preload: 0666, owner, FIFO, directory, empty, missing). Plants: handoff/LOADER-FILES-TRUST-plants.txt, 6 plants, 5 CAUGHT,
1 WARN-NO-MSG (lft-secure-forgotten caught by the preload test, not the named one; the file's msg now accepts either; not rerun).
Record D-X.283 (extends D-X.254), differences row (no compat flag, R3-style rule shared with D-X.253).
Clippy clean. `cargo xtask static`: only D-X.253 "no record" (report only, pre-existing) after the handoff path fix.

Measured (shiki, perf stat -r 50, program via `env`, origin/next products vs this branch; kernel counts noisy):
- plain dynamic start (puts): user 385,567 -> 385,866 instr (+300, deterministic); kernel 1.889M -> 1.894M..1.903M (noise about +-7k; +720 not resolvable).
- dlopen of libm: user 574,253 -> 574,466 (+213); kernel 2.384M both. strace: lseek 2 -> 1, fstat +1.
Informational: +300 user instructions per start is above the brief's +-0; cost is the verdict and the facts kept.

Gate: lft-gate (6 red: files tests made at umask 002 are now refused, fixed in the tests), lft-gate2 (2717 passed, only zone_load_alloc red: its scratch zone file at umask 002, fixed by mode 0644, verified by a direct run at umask 002; not rerun as a whole).
Final: lft-gate4 green (23 suites, 5077 passed); lft-gate3 red was a shared scratch path in files_trust, fixed.
Open: loader_owner is None when the owner is the unmapped
overflow uid (a mapped 65534 not told apart); F8 (time.rs) taking the per-process Who from auxv is a later story (K2).
Next step if the gate is red: read ~/lft-gate.log on shiki, fix, rerun.

## LOADER-FILES-TRUST-2 (test placement only)
Branch task/loader-files-trust-2. The three files_trust cases now live as `mod files_trust` in crates/ld/tests/search_cache.rs; files_trust.rs deleted, no new test binary. Code unchanged. Plants: handoff/LOADER-FILES-TRUST-2-plants.txt (same six, run with --test search_cache). Gate loader-files-trust-2-gate and plants loader-files-trust-2-plants green on the final head. Nothing left.
