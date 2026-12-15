# LOCALE-FILES-TRUST-5 handoff (TF-5, leg 6)

Branch task/locale-files-trust-5 (stacks on task/locale-files-trust-4), head in handoff/reports/LOCALE-FILES-TRUST-5.json.

Done (review CR-LOCALE-FILES-TRUST-4-R3, three blockers, nothing else):
- Merged origin/next first. LOADER-FILES-TRUST had made `Who` take lazy owner probes (real user, overflow ID) and
  moved `unmapped_owner` into `niji::time`. Resolved onto that, no second copy:
  - `trust_report::second_verdict`, `refused_stands`, and the copies of `unmapped_owner`/`read_proc_text` are gone
    (blocker 1's inverted name goes with the function). `trust_report::judge_file` is the one verdict-and-report of the
    zone and locale readers (one `trust::verdict` with lazy probes, report when `reportable`); the zone reader's own
    `report_refused_zone` is gone too, so the zone reader also prints the `LD_DEBUG=trust` line.
  - `boundary/src/trusted.rs::open_judged` is the one open-fstat-judge-map sequence; `ld/trusted.rs::open_trusted` is
    a thin door over it with the loader's signature and view mapper (no second copy of the sequence). The empty-file
    check (absent, never reported) moved into `open_judged`.
- Blocker 2: `Opened::Ignored`'s fields now have callers (the loader's `system_file`), so the `#[allow(dead_code)]`
  and its false comment are deleted.
- Blocker 3: `report_in` takes the LD_DEBUG answer as a closure, asked after the SeenInProcess check and only when not
  secure; `report_refused` passes `debug_asks_trust`. Test `repeated_locale_refusal_reads_no_environ` (crates/core/tests/time_load.rs)
  counts openat with `Faulty`: the second refusal of one version opens nothing.
- Plants: handoff/LOCALE-FILES-TRUST-5-plants.txt, 4 CAUGHT.

FULL: the train's (Cargo.lock / Cargo.toml: build configuration, from the merge). Ran instead: clippy, static, and
`cargo test` of niji (time_load, trust_report, locale_data), niji-boundary (lib, s07_locale_symbols, locale_ctype_l),
niji-trust, niji-ld (preload, search_cache, exec_stack, dlopen, reloc): all green.

Not done (the review's notes, outside "no other change"): `log_acceptance` in ld/exec_stack.rs keeps its own
/proc/self/environ loop; the secure-process guard in `report_in` is not told apart by a count (no plant);
release note wording for LOCALE-FILES-TRUST-4; test writes markers in /dev/shm.

Do not redo: the above. Next step: none.
