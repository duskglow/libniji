# STARTUP-ALIGN-16-2: proof of STARTUP-ALIGN-16 (start-up text that is no exported entry keeps 16 bytes)

Branch `task/startup-align-16-2` (the commits of `task/startup-align-16` plus this run's records). Head: see the
hand-back. The design and the code are STARTUP-ALIGN-16's (handoff/STARTUP-ALIGN-16.md); this run changed no code.

## Why the last run went red

`startup-align-16-hbc-lint` (keke) ran `static-checks` in the role, which still held 77bd28ca5: the final prose commit
8459fdadb (D-4.33's body on one line) had never been synced there, so the records check failed on the old record.
`static-checks` writes its output to `target/static.log`, hence the empty job log. On 8459fdadb itself `cargo xtask
static` and `cargo xtask clippy` are clean (mei, this run, foreground). Not a code defect; this run syncs every head.

## The entry-lowered plant

plants-5 (keke) ended WARN-NO-MSG for `entry-lowered`: the mutant was caught by the right contract
(`FN-ALIGN-EXPORTS BROKEN: __fork@@GLIBC_2.2.5: entry at 0x4ba20 (32 mod 64) ... (decision D-4.33)`, `xtask so` exit
non-zero), but the plant's `msg:` expected different wording. The regex now names the contract line; rerun as
`startup-align-16-2-plants` on mei (handoff/STARTUP-ALIGN-16-2-plants.txt).

## Numbers (this run; Skylake-SP = mei, Ivy Bridge timing = kotori, booked)

Base = ff1a0bf92 (the branch's merge base with next), branch = 8459fdadb code; release products for both.

- Release window report, Skylake-SP: identical to Zen 1. Bin 0 64328 -> 64200 bytes (headroom 184 -> 312), bin 1
  61564 -> 60620 (3972 -> 4916), bin 2 65473 -> 63937 (63 -> 1599), bin 3 unchanged; joint headroom of bins 0 and 2
  247 -> 1911 bytes; windows per mode unchanged (float 1, fork 2, locale 2, localtime 2, tool 2, true 1).
- hot_text_products, release, Skylake-SP: all 15 COUNT lines identical base vs branch (sorted diff), e.g. dynamic
  empty main 137679 user instructions, mode true/locale/tool 55/76/81 page faults. Green in release and fast.
- cbench_startup instructions, Skylake-SP (counted, median of 3): startup_instr_c 2248 = 2248, setloc 55630 = 55630,
  wctype 56110 vs 56109, printf 60294 vs 60301 in the first pair. The +7 is the tree's path, not the change: the two
  staged trees unpacked at paths of the same length count printf 60300 (base) vs 60299 and 60300 (branch).
- Timing, Ivy Bridge, booked, 6 interleaved rounds per side, medians branch/base: exec_true_static 0.996,
  exec_true_echo 1.001, exec_hello_locale 1.009, spawn_bin_true 0.999, startup_instr_c 0.966, setloc 0.986,
  wctype 1.035, printf 1.018, kinstr_c 1.011. The exec rows' ranges overlap (e.g. exec_true_static base 389.6-399.5 us,
  branch 389.1-400.5 us); the startup_instr rows spread 7-11% within one side. Within noise.

## Open (rulings already filed by STARTUP-ALIGN-16, #10081 and #10082)

- +1664 bytes over bins 0 and 2 instead of the brief's ~4 KB: most padding precedes exported entries, which keep 64.
- No product-level headroom floor; the revert-to-64 plant is caught by the rule's unit test.
- The `.comment` (compiler-made object) condition is not planted.

## What not to redo

Zen 1 and Skylake-SP counts, the timing, the window report, static and clippy on 8459fdadb.

## Exact next step

None for the code. If the plants job or the hand-back check is red, read its log first.
