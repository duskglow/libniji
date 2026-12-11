# CODE-HEALTH-TOOL handoff

Branch `task/code-health-tool`, code head f3b625bf6 (on next 1ff4cfa16). `cargo xtask health` (xtask/src/health.rs and
health/{scan,copies,refs,comments,report,tests}.rs) measures the CODE-HEALTH-BASELINE signals per crate, plus the
coordinator's comment signals (history narration, one-line comments restating the next line, comment blocks longer
than their code). Options: `--list <signal>`, `--json F`, `--tsv F [--check]`, `--base <ref>` (git archive, no
checkout; per-crate deltas, then new/grown sites by fingerprint). Nothing is gated yet (CODE-HEALTH-RATCHET).

## Decisions in force

- One stripper: `policy::strip_marked` (comment-line marks, char literals blanked to `''`, `br"..."`); `strip` wraps
  it. The old stripper read `b'"'` as a string start. In boundary/conv.rs, a `b'"'` at line 543 hid two `unsafe`
  sites from unsafe-audit. Their comments now say `UNSAFE(slice)` (comment-only; static green). Every audit using
  `strip` sees the corrected text.
- health takes the walker and stripper as `health::Tools` from `main.rs::health_tools()` (as arch does): the
  audit modules stay leaves (`affected::tests::audit_modules_are_leaves`).
- Test code is decided by declaration (`#[cfg(test)] mod x;` with `#[path]`, inline `#[cfg(test)]`/`#[test]` items,
  `#![cfg(test)]`), not by file name. Calls from inline tests count as test uses.
- The C layer is `csys/src` (area `csys`, in the library total). The prototype did not scan it.
- Thresholds unchanged (80 lines, 25 decisions, depth 6, 120 chars, 2 000 lines, windows 8/12).

## Agreement with measure.py (prototype rerun on 1ff4cfa16; library = all areas but xtask)

| signal | prototype | tool | why |
|---|---|---|---|
| long / branchy / deep fns | 44 / 100 / 49 | 44 / 101 / 50 | Char literals and `;` in `[T; N]` signatures no longer hide or merge bodies (14 002 functions vs 13 853) |
| exact-copy lines | 579 | 579 | Same |
| renamed-copy lines | 1 543 | 1 511 | ld/elf.rs's 32 self-copy lines are gone. Not traced; probably stripped strings (`""` versus length-kept blanks) change which lines reach 12 characters |
| long lines | 3 525 | 3 020 | Lines in inline test code are excluded (brief scope); csys adds 39 |
| code lines | 153 996 | 153 512 | `#[cfg(test)]`/`#[test]` items outside test modules are now test code; csys adds 351 |
| allows (no reason) | 1 659 (55) | 1 679 (55) | Multi-line `#[allow(..)]` attributes are now parsed |
| tier fns / memo statics | 316 / 22 | 319 / 22 | Functions newly found (above) |
| shortcut pairs | 15 | 14 | Not traced (reported list) |
| unreferenced / test-only | 25 / 168 | 16 / 198 | Calls from inline tests are test uses; `#[path]` test files |
| history comment lines | 1 474 | 1 624 | Different matcher (story-id and date rules ported, not regex-identical); reported only |

## Cost (job `code-health-tool-counts2`, kanon, 3 runs, `perf stat -e instructions:u`, via `cargo xtask`)

`cargo xtask health --json --tsv`: 7 775 115 014 / 7 781 110 081 / 7 777 812 369. `cargo xtask unsafe-audit`:
9 164 142 648 / 9 164 139 445 / 9 164 144 077. Ratio 0.85 (target under 3). Both include cargo's start-up.

## Jobs on f3b625bf6 (kanon)

Plants `code-health-tool-plants3`: 8 of 8 CAUGHT. Gate `code-health-tool-gate2` (direct tier, 225 targets because of
the conv.rs comment lines): rc 1, 15 steps ok, 6 FAIL. Every failure is a credential or user-namespace test
(conformance s17_setxid, s17_setxid_ids, s17_initgroups, langpack_equals_the_reference: kanon's `unshare -r`
fails outside any job, flag #10556), except `plants::tests::every_build_of_a_run_gets_one_build_tag`. That test
failed once in the parallel run and passed 3 of 3 alone; plants.rs is untouched by this branch. Job `code-health-tool-xtask` on the same tree: `cargo test -p xtask --bin xtask`
807 passed (the flaky test among them), `cargo xtask static` green. gate2 is SUPERSEDED for that reason. Superseded: `code-health-tool-gate` (77e8e2938) red on `audit_modules_are_leaves` (fixed
in f3b625bf6) and on products tests that need `unshare -r`, which fails on kanon outside any job (uid_map EPERM;
flag #10556). `code-health-tool-plants` was refused (plant line syntax), `plants2` and `counts` ran on 77e8e2938.

## Precision (top 10 sites per gated signal, library and xtask)

Judged from each site's metrics, names and the plan's hot-spot reads; not every function was read line by line.

| signal | harder code / top 10 | note |
|---|---|---|
| long fns | 9 | `so.rs::run_so_only` (250 lines, 30 decisions) is a linear sequence |
| branchy fns | 9 | `main.rs::main` (97) is a flat dispatch match |
| deep fns | 10 | Includes short deep ones (`fs_order::fn_bodies` 32 lines, depth 8) |
| renamed copies | 3 | Top sites are export families within one file (ctype classes, pwent/grent). Repetitive, not hard; table candidates |
| huge files | 5 of 5 | affected.rs, so.rs, dlopen.rs, elf.rs, stdio_compat.rs |
| allows without reason | 0 | A documentation rule, not difficulty (data.rs `non_upper_case_globals` on C globals) |
| shortcut pairs | 6 | strz/wcsz/cplx families are the named erosion; `resize_slow`, `*_cold` are sound tier splits |
| restating comments (reported) | about 6 of 10 sampled | `/// \`pidfd_open\`.` on `fn pidfd_open` restates; `/// \`pthread_create\`.` on `fn create` names the export |

No threshold change follows from this table. The renamed-copy precision argues for gating it as drift risk, not as
difficulty.

## Open questions, next step

- RATCHET: gate per crate counts and per-function growth from `--base`. Comment signals stay reported.
- Plans doc and measure.py live on the unmerged task/code-health-baseline branch (flag #10513).
