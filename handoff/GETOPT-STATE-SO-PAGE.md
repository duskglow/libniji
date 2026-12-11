# GETOPT-STATE-SO-PAGE: getopt's state in libc.so.6's start-up cluster, shared library only

**Branch** `task/getopt-state-so-page`, stacked on `task/libc-data-startup-pages-2` (61e3669f3, not yet on next).
Code commit 093c17c7e; this note and the report on top. Decision D-X.226 (reserved; amends D-X.224).

## What changed

* `crates/libc-so/startup-state.list`: a new entry marker `so-only` (after `fast-only` if both). getopt's nine
  statics (`niji_boundary::options::{LOCK, NEXT, CURSOR, FIRST, LAST, ENDED, OPTOPT, STARTED, POSIXLY}`) are the
  first such entries.
* `xtask/src/coldbss.rs`: `declared` parses the marker; `state_list`/`split_so_only` split the list once;
  `move_startup_state` (archive both libraries come from) takes the plain entries only; `move_relocated_data`
  (libc.so.6's `libc-so-input.a` only) reads the `so-only` entries itself (`relocated_data_plan`), so no caller
  can leave them out; an entry naming no section is a build error, as for every entry. libc.a is not touched.
* Unit test `so_only_entries_join_the_library_pass_only`; plants `handoff/GETOPT-STATE-SO-PAGE-plants.txt` (4).

## Finding (premise correction)

Moving `NEXT` alone (first counts run, `getopt-state-so-page-counts`, same code with only NEXT declared) put it in
`.data1` (0x5511c0) but ls stayed at 86 faults: `FIRST` and `LAST` (also `.data`, written by the same first
`getopt_long`) stayed on the page 0x54c000. Hence the whole state is declared.

## Numbers

Job `getopt-state-so-page-gate` (mei, role s3) runs `counts.sh` (mei:~/work/getopt-state-so-page/): base kit next
dc4cb6ded vs the predecessor's final products (`prev`) vs this story's (`new`), `--version`, median of 11, ASLR off,
empty environment. See the gate log's "== prev" and "== new" tables; the hand-back quotes them if the job ended.

## Do not redo

* NEXT alone: no gain (above).
* A second list file for libc.so.6 / trace keys: rejected in D-X.226.

## Next step

If the gate or plants were still queued at hand-back (mei saturated by a snapshot batch): read
`~/logs/getopt-state-so-page-gate.log` and `-plants.log` on mei; decision rule: ls new <= prev - 1 faults, no
instruction row above +0.1% vs prev, libc.a contracts (hot_text_products, cargo xtask test) green.
