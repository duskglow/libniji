# PRECHECK-WASTE-CHECKS: precheck fails a new whole-input measure, tail cost or single-thread lock

Branch `task/precheck-waste-checks`. Code: `xtask/src/waste.rs` (module doc has the rules), wired in `main.rs`
(`measure-sites` static check, `waste-counts` command, the precheck wrapper) and `precheck.rs` (check
`waste-counts`, after `static`). Data: `bench/waste/{tailcost.c,limits.tsv,measure-sites.tsv}`. No library code.

## What each part does (measured on shiki, Haswell E5-2697 v3)

1. `cargo xtask static` / `measure-sites`: 519 reader calls in crates/boundary/src, each with a reason line
   (multiset on file, enclosing fn, reader; line numbers are not keys, so edits that move code keep their lines).
   Seeds: 99 `INSTANCE: <brief>` lines (PERF-WIDE-CURSOR 59, PERF-NUM-PARSE-CURSOR 19, PERF-SPAN-CURSOR 15,
   STRPTIME-SETUP-ONCE 6; mapped by function name from INVENTORY.md), 420 `SEED:` lines (no reason written yet).
   The audit's 464 counted the first reader per line and stopped at the first `#[cfg(test)]`; this scan counts every
   call and exempts test / self-test items precisely. The same check requires every export (`extern "C" fn`)
   holding a reader call to be named by a `tail` row of limits.tsv or a `norow` reason: 48 covered, 368 `norow`
   lines seeded `SEED: no tail row yet`.
2. precheck `waste-counts`, tail rows: 39 rows (the audit's), slope = T 4000 minus T 0 instructions per call;
   limits = today's slopes (ceil); red above limit + 16 + 1%. Shiki's slopes equal the audit's Zen 1 slopes within a
   few instructions (e.g. strspn 318 vs 312, wcscmp 40000 both).
3. precheck `waste-counts`, locked rows: Intel raw 0x21d0 (LOCK_LOADS), AMD 0x0c25; calibration read 1.00 on shiki.
   Limits: malloc_free_256k 4.00, rand 2.00, the other 7 rows 0.00; red above limit + 0.25. A calibration outside
   1.00 +- 0.05, or no raw counter (VM, other vendor) is a NOTE "no locked-op counter: ...", not red.
   Note: the audit's AMD numbers (calibration 0.82 + 0.09 = 0.91 for libniji's static build) would fail the
   calibration on keke; not verified here (no Zen host in this run).

Cost: the program runs 0.21 s; precheck `waste-counts` 2.9 s with current products (2.6 s of it `cargo xtask so`,
a product-cache hit); a stored pass (key: libc.a, crt1, program, limits, xtask binary, cc, CPU) skips the count.
If the products are not current, the check's `cargo xtask so` builds them (260 s on the first run here: the xtask
binary is in the product set key, so any xtask change rebuilds the products).

## Open questions / for the coordinator

- Overlap with EFFICIENT-BY-CONSTRUCTION (pillar 1 lint): part 1 is here; if its implementation brief carries a lint,
  this one can be its base (the reason file is the allow-list it asks for).
- 420 `SEED:` reasons and 368 `norow` seeds are a labelled gap, not reviewed reasons. Writing them is a mechanical
  follow-up per section (or falls away with pillar 1's cursor).
- Limits are host-independent in this version. If a host's string kernels have another per-byte cost, a row could
  read differently there; shiki and the audit's Zen 1 agree, the Skylake-SP host is unmeasured.

Jobs (shiki): precheck-waste-checks-gate (affected: ok; FULL is the train's: main.rs, precheck.rs), precheck-waste-checks-plants-2
(6 of 6 CAUGHT). Superseded: precheck-waste-checks-plants (the atomic plant on `alloc_small` survived: malloc(64)
does not reach it; the plant now sits on the exported `malloc`).

## Next step

Fixing briefs (PERF-*-CURSOR, STRPTIME-SETUP-ONCE, HEAP-LARGE-MODE) lower their rows in limits.tsv (`cargo xtask
waste-counts --reference` prints the reference slope) and drop their `INSTANCE:` lines with the measure.
