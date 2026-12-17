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

## Leg 2: gate red on DYN_TRUE_BOUND (47 vs 45), cause found (flag #13476, RULING NEEDED)
- Gate `trust-localtime-faults-gate` (7804e3c52): 1 red, `init_dynamic_startup_only_program_stays_within_its_page_fault_bound`
  47 of 45. Localtime rows green: start-up + first localtime_r 38 faults (ratio 1226/1259; next: 42).
- A/B on keke n1, back to back: next 457151f63 = 45 (`tlf-dyn-base`); parser-only variant (this branch with
  the phase! placement reverted) = 47 and localtime 40 (`tlf-dyn-v1`). The parser causes the +2, not the phase placement.
- Fault map of dynamic `true` (`tlf-dynmap-base`, `tlf-dynmap-v1`; scratch mapdyn.sh + dynmap.py; 3 identical runs,
  probe 135 -> 137): every libc.so/ld.so text page is the same; the +2 are the program's own `.bss`. libc.so
  `.data1` (start-up cluster, align 4096) moved by 8 bytes, which put `stderr` exactly on a page boundary
  (0x5b6ff0 -> 0x5b7000). ld aligns a copy relocation by the source address, so the program's `stdout`,
  `stderr` and `__environ` copies each get a page (program `.bss` 0x30 -> 0x1010).
- This is a shared layout hazard, not this path's work: any 8-byte change in the start-up cluster can put an
  exported object on a page boundary. Recommended (flag #13476): its own story. `cargo xtask so` should place the exported
  (copy-relocated) objects at fixed small offsets at the start of the start-up cluster and check that no
  exported object's address is aligned to more than the object's own alignment. This story then stacks on it. Not tuned locally.

## Jobs
- keke: trust-localtime-faults-gate (red, above), tlf-dyn-base, tlf-dyn-v1, tlf-dynmap-v1, tlf-dynmap-base,
  trust-localtime-faults-plants (plants file handoff/TRUST-LOCALTIME-FAULTS-plants.txt, dir plants-1).

## Next step (exact)
1. Ruled (COORDINATOR NOTE 18:32Z): the fix is its own story COPYRELOC-ALIGN-GUARD (prio 88). This story is INCOMPLETE
   and stacks on it. Do not chase the 8 bytes. Once it lands: sync this branch with `--base` on it and rerun only the gate
   (`cargo xtask precheck && cargo xtask affected --run`); expect DYN_TRUE 45, localtime 38.
2. Plants: `trust-localtime-faults-plants` started 18:30Z on tree f15c44d8 (d54fc5d0d); read its result (the plant must be
   caught: localtime 40 > bound 39). If it is not caught, change the plant's cmd to the fault map (expect 40, not 38).

## Earlier (leg 1)
- keke `trust-localtime-faults-gate` (precheck + `cargo xtask affected --run`) started on 7804e3c52 (code tree).
- Plants: NOT STARTED. The sync of d54fc5d0d returned BUSY (rc 4) while the gate ran.
- Scratch jobs: tlf-map-base2, tlf-map-head, tlf-map-fix (fault maps above, in /dev/shm/claude/TRUST-LOCALTIME-FAULTS).

## Open / informational
- The first-call `.lbss` cluster is not contiguous across archive members (big `.lbss.*` tables between phase
  sections of different members). It is a layout fix (coldbss ordering), not this path. Worth its own story.
- The row is not re-based (D-X.264(4)).
