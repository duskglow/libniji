# TRUST-LOCALTIME-FAULTS / TRUST-LOCALTIME-FAULTS-2 (owe #832)

Branch `task/trust-localtime-faults`, verified code head `cac2b455f`, merged onto `origin/next` `dc8557302` (which includes `COPYRELOC-ALIGN-GUARD`, `4379eb432`).

## Status: COMPLETE (ready to land)
- `COPYRELOC-ALIGN-GUARD` (`4379eb432`) landed on `origin/next` and was merged into this branch (`0777dd84a`), resolving the earlier `DYN_TRUE_BOUND` copy-relocation alignment hazard (47 -> 45).
- Code head `cac2b455f` passed gate (`affected --run`), all 7 plants (`handoff/TRUST-LOCALTIME-FAULTS-2-plants.txt`), and `precheck`. No open rulings.

## Code & tests
- `crates/core/src/time.rs`: `OVERFLOW_UID` is placed with `niji_kernel::phase! { first_use(localtime), zeroed }` so it lands in the first-call cluster alongside `time_compat::GENERATION` rather than on a `.bss.*` page of its own; `read_overflow_uid` parses `/proc/sys/kernel/overflowuid` via `trust::number`.
- `crates/trust/src/trust.rs`: `trust::number` is a byte-wise decimal `u32` parser (optional leading `+`, ASCII digits, checked mul/add, no UTF-8/generic integer parse window). `trust::tests::uid_map_scan` covers digit bounds (`0`, `9`, `1/`, `1:`), signs (`+7`, `+`, `++1`, `-1`), empty input, and mul/add overflow (`4294967295`, `4294967296`, `4294967300`).
- `crates/products/tests/image/hot_text_products.rs`: added deterministic placement test `init_localtime_overflow_uid_is_in_the_first_use_cluster` checking both `startup-state.tsv` (`.bss.niji.phase.use.4localtime.niji::time::OVERFLOW_UID` -> `.lbss`/`.data1`) and `objdump -t target/niji/libc.a` (`*4niji4time12OVERFLOW_UID` in `.lbss`/`.data1`). This replaces the run-1 plant's reliance on `init_first_localtime_r_stays_within_its_page_fault_bound`, whose `LOCALTIME_RATIO` headroom let +2 faults survive.
- `crates/core/tests/overflow_uid.rs`: added `overflow_uid_reads_proc_value` verifying `OverflowUid::new().get(&CSys)` parses `/proc/sys/kernel/overflowuid` (including trailing newline trimming).

## Plants (`handoff/TRUST-LOCALTIME-FAULTS-2-plants.txt`, mirrored in `handoff/TRUST-LOCALTIME-FAULTS-plants.txt`)
All 7 plants verified caught on `cac2b455f`:
- `overflow-uid-own-page` (`crates/core/src/time.rs`): caught by `hot_text_products::init_localtime_overflow_uid_is_in_the_first_use_cluster`.
- `overflow-uid-no-trim` (`crates/core/src/time.rs`): caught by `overflow_uid::overflow_uid_reads_proc_value`.
- `number-empty-zero`, `number-no-plus`, `number-digit-upper`, `number-mul-wraps`, `number-add-wraps` (`crates/trust/src/trust.rs`): caught by `trust::tests::uid_map_scan`.

## Fault map (run 1 on keke, Zen 1; static page_faults probe, `relay localtime` under `unshare -r`, no locale bind mount, `setarch -R perf record -e page-faults -c 1 -d`, tools/hottext/faultmap.py; 3 identical runs each)
- 884847086: 38 (equals the probe's own count and the premise's 38).
- next 457151f63: 41 (premise, via the test harness with the locale archive bind mount: 42).
- Own (the overflow-owner path): +2 `.bss` page of `niji::time::OVERFLOW_UID` alone (read fault, then write fault); +1 text window `core::str::from_utf8` (+ generic u32 parse), paid in both trees.
- Layout (not this path): +2 the first-call `.lbss` cluster split: `SECURE.0` and `time_compat::GENERATION`/`HEAD` sit on a page apart from `ENV_OWNED`/`TABLE_ON` (base: one page), with `heap::RESERVE_MEM` (64 KiB) and `locale::classes::C_TABLE` between them; -1 the `openat` text window joined another.
- This branch: 38, 3 identical runs.

## Earlier history (resolved)
- Run 1 (head `d54fc5d0d` on `origin/next` `457151f63`) was blocked on `DYN_TRUE_BOUND` 47 vs 45 because shifting libc.so `.data1` by 8 bytes put `stderr` on a page boundary, giving copy-relocated `stdout`/`stderr`/`__environ` a page each. Filed as ruling `#13476`, fixed in `COPYRELOC-ALIGN-GUARD` (`4379eb432`), and merged here in `0777dd84a`.
- Run 1's single plant `overflow-uid-own-page` ran `init_first_localtime_r_stays_within_its_page_fault_bound` and survived within `LOCALTIME_RATIO`'s slack; fixed in `TRUST-LOCALTIME-FAULTS-2` (`cac2b455f`) with the deterministic placement test and full behavioral plant set above.

## Open / informational
- The first-call `.lbss` cluster is not contiguous across archive members (big `.lbss.*` tables between phase sections of different members). It is a layout fix (coldbss ordering), not this path. Worth its own story.
- The `LOCALTIME_RATIO` row is not re-based (D-X.264(4)).
