# STATIC-DATA-BIN-ROOM: the static start-up data bin holds start-up data

**Branch** `task/static-data-bin-room` from origin/next 1ff4cfa16. Code eb1fe5832, record + plants b8f6b27b2, this note
and the report on top. Decision D-X.231 (reserved). Build role kanon:~/w/kn1 (Broadwell-EP, 35 CPUs).

## What sat in the `.data1+.bss` bin on next 1ff4cfa16 (fast; static probe page_faults.c relinked, `nm -S`)

The bin runs from the page under its first start-up object (every RIP-relative operand of a start-up function, D-X.138)
to the end of its last: 12,232 of 12,288 bytes, headroom 56. Link order in `.data1` is the machine assembly member, the
Rust member (list order), then the C member. In order:

| bytes | members | why there |
|---|---|---|
| 0x0d8 | `niji_machine_*` thresholds (asm, `.data1` by source) | written by CPU detection at start |
| ~0x1c00 | cpu, auxv/vDSO/args, EXIT_HANDLERS (1,424), heap HEAP (5,376) + reserve, thread/rseq/TLS | written at every start |
| 456 | fork tier: timer, fork, mqueue, gai_async, aio, spawn, stacks, thread cache, ENV_LOCK, setxid, log/time locks | **not written at start**: read by every fork child (LAYOUT-DATA-CLUSTERS-5/7 put it on a start-up page) |
| ~0xc80 | stdio FREE/SLOTS/LIST, stderr FILE, `_IO_list_all`, global_locale GLOBAL/LOCK/C (2,944), NSCACHE (608) | start-up / exit flush |
| 32 | `locale::PERM_*` | **first non-C setlocale only** (mis-tiered) |
| ~0x130 | intl GENERATION/SETTINGS, stdout FILE, zone NEXT_ID, ENV_VALUES/REPLACED, intl MEMO | first-call, initialised (cannot go to `.lbss`) |
| 0x20 | C: `__libc_stack_end`, progname, environ | written at start |
| 0x20 | C: tzname, daylight, timezone | first-call, initialised |
| 8 | `.bss` head: `niji_machine_strcmp_rescans` | **never at start**: strcmp's race counter; counted as a strcmp operand |

The 8-byte reds: `.data1` ended 0x2fc0 into its page and `.bss` is 64-byte aligned, so +8 bytes put
`strcmp_rescans` (the bin's last object) at 0x3000: 12,296 > 12,288.

## What changed

* `csys/src/machine/scan.S`: the two rescan counts go to cold stubs (`niji_machine_strcmp_rescan`, `_v_rescan`) in the
  rescan-count section; the kernel jumps there (5 bytes replacing 13 per site; the short jumps to the labels stay short).
* `crates/libc-so/startup-state.list`: PERM_* to the first-call tier (zero-filled ones go to the `.lbss` cluster, which the
  first setlocale touches anyway); every start-tier entry carries `# <why the start path writes it>` (the group's own claim).
* `xtask/src/coldbss.rs` `declared`: a start-tier entry without a reason is refused (unit test; 3 plants).

## Numbers (fast, kanon; WINDOW-BIN-BYTES line of `cargo xtask so`)

* `.data1+.bss`: 12,232 -> **12,168 bytes** (headroom 56 -> 120), 84 -> 82 objects, 3 pages touched before and after;
  written data pages 6 of 6 before and after. No start-up object in `.bss` now: `.data1` growth no longer jumps 64 bytes.
  Getopt's 8-byte state (LIBC-DATA-STARTUP-PAGES) now fits (12,176).
* Release (job `static-data-bin-room-startup2`): `.data1+.bss` 12,168 of 12,288 (headroom 120), 80 objects, 3 pages; written
  pages 7 of 7; `hot_text_products` 44 passed. Release base not measured here (D-X.138 era level 11,784 is stale).
* Jobs on tree b8f6b27b2 (code final): gate (precheck GREEN; affected red only where kanon lacks user namespaces, #10672),
  plants 3 CAUGHT, startup2 green, so1 (fast bin). Superseded: `static-data-bin-room-startup` (killed by SIGTERM mid `cargo xtask test`).

## Open (RULING NEEDED)

* The fork tier (456 B) is the largest non-start member. Moving its zero-filled part to the head of the Rust member's
  `.bss` (after the bin, same page while it fits) needs: the `.bss` order of that member (order_sections only permutes
  listed slots, so all of the member's `.bss` sections must be listed), and `init_startup_data_accesses_are_in_the_data1_cluster`
  to accept that place. Recommend: do it, measuring the fork-child faults (release `fork` mode) before/after.
* The data set is every operand of start-up functions (cold paths included). A trace-keyed data set would remove the
  remaining false members by construction (EXIT_HANDLERS is charged 1,424 bytes, start touches its head).

## Do not redo

* Raising the bin's page count (the brief forbids it); declaring `strcmp_rescans` into `.data1` (keeps a never-written
  object in the bin).

## Next step

Fork-tier move above, after the ruling.
