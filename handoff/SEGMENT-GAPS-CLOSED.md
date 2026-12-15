# SEGMENT-GAPS-CLOSED: handoff (leg 2, hand-back)

Branch `task/segment-gaps-closed`; head 6b51d4054 (code db538309e; later commits: handoff, report, D-X.288 record). Role shiki:~/w/sh4.

## Decisions in force
- D-X.288 (records/decisions/D-X/D-X.288.toml; the plan view is generated): the read-only PT_LOAD of libc.so.6 and ld.so starts on
  the page after the text, led by `.niji_ro_lead` (zero file bytes up to `.startup_ro`'s alignment in libc, the text's
  64 KiB phase in ld.so). Content addresses do not move. Report option (a); the padding is never executable.
- `cargo xtask so` refuses an image with a gap between PT_LOADs (`segment_gap_errors`) or a lead that is not
  `PROGBITS` with flags `A` (`ro_lead_errors`, added in leg 2: without the lead object GNU ld made the padding
  `NOBITS WA` in libc and `PROGBITS W` in ld.so, and the gap checks still passed; plants libc-link-no-lead and
  ldso-link-no-lead survived until then).

## Proof (shiki, Haswell-EP, load 10-17 while plants and the gate ran)
- VMA lists, plain dynamic start, ASLR off (method of docs/plans/TRUST-KERNEL-COST, smaps.sh): base (next 476ae555)
  28 VMAs, head 26, Rss 1176K both. Gone: libc's `---p` page (c8f000-c90000) and the anonymous page inside ld.so's
  gap (f7f000-f80000); that small anonymous mmap now merges with its neighbour (89a000-89e000).
- QUIET HOST (load 0.6, counts-3, 45 rounds): head -6.1k [IQR -8.9k, -0.0k], floor -1.8k [-5.9k, +3.1k]; user +1,
  faults 131.8 vs 131.9, Rss 1168K vs 1176K. This is the run that counts; the loaded runs below agree in sign.
- Kernel instructions per start (swap2.sh/summ.py, perf stat -r 50 under `env LD_LIBRARY_PATH`, paired rounds vs
  base; floor is a byte copy of base): 45 rounds: head -4.0k [IQR -7.4k, +0.8k], floor +1.4k [-3.5k, +6.1k];
  15 rounds: head -5.9k [-15.0k, +1.1k], floor +3.7k [-4.5k, +5.9k]. Lower in both sets, but the IQRs overlap the
  floor's, and the saving is below the report's -13.7k (that was measured against a different layout; it said the
  per-VMA cost is non-additive).
- User per start: head -5 / -4 (median paired), floor +50 / +44; faults 131.7 vs 131.8. Both <= next.
- Logs: shiki ~/logs/segment-gaps-closed-counts{,-2}.log; scripts ~/work/SEGMENT-GAPS-CLOSED/proof.sh, summ.py.
- A direct run without `env` is not possible: libniji resolves libc.so.6 only from its libdir or LD_LIBRARY_PATH,
  never DT_RUNPATH (recorded difference), so that run (counts-direct) measured a failed start. Disregard it.

## Jobs (shiki)
segment-gaps-closed-plants-2 (9/9 CAUGHT on db538309e), segment-gaps-closed-counts-2 (45 rounds),
segment-gaps-closed-gate-2 (direct tier; label segment-gaps-closed-gate is a killed run, rc 124, and a relaunch
that never started), segment-gaps-closed-release-layout (NIJI_FULL_PROFILE so + hot_text_products: 47 passed, 19 skipped), precheck.
Gate-2 green on c2f1a6c86 (13 min); the commit on top touches only handoff/.

## Not to redo
Toy findings of leg 1 (pad variants, header rewrite) stand; see D-X.288's rejected list.

## Open
- Kernel saving: quiet-host IQR wholly <= 0 (counts-3); still below the report's -13.7k (different base layout).
- INFORMATIONAL: two START-WRITABLE-LAYOUT jobs (release-layout-2/-3) have been waiting in shiki:~/w/sh4 since ~02:00Z.
  Their `pgrep -f "shared:start-writable-layout-gate-N"` loop matches its own shell, so it never ends. Left
  running (not mine).
- Health note (precheck): build_so_only grew 252 -> 254 lines (D-X.233 threshold) by the lead object wiring;
  left as is (a refactor of so.rs would void the gate and plants runs). Next touch of so.rs: move the new part out.
