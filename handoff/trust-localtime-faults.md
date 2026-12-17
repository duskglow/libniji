# TRUST-LOCALTIME-FAULTS (owe #832)

Branch `task/trust-localtime-faults`, head d54fc5d0d (code commit 7804e3c52), on origin/next 457151f63.

## Fault map (keke, Zen 1; static page_faults probe, `relay localtime` under `unshare -r`, no locale bind mount,
`setarch -R perf record -e page-faults -c 1 -d`, tools/hottext/faultmap.py on the counted child; 3 identical runs each)
- 884847086: 38 (equals the probe's own count and the premise's 38).
- next 457151f63: 41 (premise, via the test harness with the locale archive bind mount: 42).
- Own (the overflow-owner path): +2 `.bss` page of `niji::time::OVERFLOW_UID` alone (read fault, then write
  fault); +1 text window `core::str::from_utf8` (+ generic u32 parse), paid in both trees.
- Layout (not this path): +2 the first-call `.lbss` cluster split: `SECURE.0` and `time_compat::GENERATION`/`HEAD`
  sit on a page apart from `ENV_OWNED`/`TABLE_ON` (base: one page), with `heap::RESERVE_MEM` (64 KiB) and
  `locale::classes::C_TABLE` between them; -1 the `openat` text window joined another.
- This branch: 38, 3 identical runs. `OVERFLOW_UID` is `phase! { first_use(localtime), zeroed }` (it lands next
  to `GENERATION`, a page the zone load writes); `trust::number` is one byte-wise decimal parser (optional `+`,
  digits, no overflow; accepted forms unchanged) used by `read_overflow_uid` and `UidMapScan`. The unit test
  `uid_map_scan` was extended with the parser's cases.

## Jobs
- keke `trust-localtime-faults-gate` (precheck + `cargo xtask affected --run`) started on 7804e3c52 (code tree).
- Plants: NOT STARTED. The sync of d54fc5d0d returned BUSY (rc 4) while the gate ran.
- Scratch jobs: tlf-map-base2, tlf-map-head, tlf-map-fix (fault maps above, in /dev/shm/claude/TRUST-LOCALTIME-FAULTS).

## Next step (exact)
1. `ssh keke '~/bin/jobwait trust-localtime-faults-gate'`; read the log's `faults localtime: ... runs` line (the
   harness count on this branch). Fix anything it finds.
2. Sync d54fc5d0d (or later head) to keke n1; start plants:
   `setsid nohup ~/bin/jobrun trust-localtime-faults-plants plants -- sh -c '. ~/.cargo/env; cd ~/w/n1 && cargo xtask plants handoff/TRUST-LOCALTIME-FAULTS-plants.txt --dir /dev/shm/claude/TRUST-LOCALTIME-FAULTS/plants-1 --timeout 1200' >/dev/null 2>&1 &`
   The plant enforces LOCALTIME_RATIO (1259/1259 of the reference's 31 = 39). If the unplanted harness count is
   over 39, the plant cannot be judged by the bound: change its cmd to the fault map (expect 40, not 38).
3. Report json handoff/reports/TRUST-LOCALTIME-FAULTS.json, `ops handback-check`, hand back.

## Open / informational
- The first-call `.lbss` cluster is not contiguous across archive members (big `.lbss.*` tables between phase
  sections of different members). It is a layout fix (coldbss ordering), not this path. Worth its own story.
- The row is not re-based (D-X.264(4)).
