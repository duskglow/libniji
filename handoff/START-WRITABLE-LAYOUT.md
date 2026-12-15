# START-WRITABLE-LAYOUT: libc.so.6 and ld.so write fewer pages at start

Branch `task/start-writable-layout`, base origin/next 6b761cb1e. Role shiki:~/w/sh4. Decision D-X.285.
Bar revised by the coordinator (#12644): relro 8 -> 7 pages, no `.data1` packing, ld.so state/text where measured.

## Done
* libc.so.6: linker-script fragment `RELRO_DYNAMIC_LAST` (xtask/src/so/checks.rs) puts `.dynamic` after `.got`.
  Relocations write 7 RELRO pages (was 8; `.got`'s last 40 words had a page of their own). `relocated_data_errors`
  now also checks that RELRO's relocated sections take no more pages than their size needs.
* ld.so: `coldbss::move_page_cold` renames page-aligned `.lbss.*` tables (`ld::image::ARENA`) to `.lbss_page.*`,
  placed after `.lbss` by the interpreter's span script, so `.lbss` (led by `ld::dlopen::NODES`, DL-23-2) starts on
  the page `.bss` ends on. `lbss_head_errors` checks it after the interpreter's link.
* Measured (scratch scripts in ~/work/START-WRITABLE-LAYOUT on shiki: counts2.sh, fmap.sh, dirty.py, relocmap.py):
  ASLR off, median of 5, explicit loader, ls/sed/bash/gawk `--version`, C and en: -1 fault, -31 to -33 instructions:u
  on all 8 rows (e.g. ls en 128 -> 127, gawk C 172 -> 171). Fault map: the saved fault is ld.so's anonymous bss (written
  bss pages 5 -> 4). libc's 0x549000 still faults once, now as a read of `.dynamic`'s tail (was a COW of `.got`): one
  private page fewer per process, same fault count.

## Measured and not done
* `.data1` packing: soft-dirty cleared at `__niji_libc_early_init`, read at exit_group: all 3 `.data1` pages are
  written again by start-up code (ls, sed, gawk). 0 gain.
* `.data.rel.ro` ordering: all 211 input sections carry relocations; no relocation-free bytes. The floor is 7 RELRO +
  3 `.data1` = 10 pages; lowering it needs smaller RELRO content (pointer tables as offsets): follow-up story.
* libc.so.6 `.lbss`: page-aligned by design (first-call cluster lead), so `move_page_cold` is interpreter-only.
* ld.so text: already traced (LAYOUT-LDSO-ORDER). Base `ls` faults 6 text pages (0x1000, 0x15000, 0x30000, 0x39000,
  0x45000, 0x72000 file offsets). Not attempted in this run (budget); next step: check which of those touchers (the
  assembly entry/compare functions, `tls::layout`, `needed_version_name`) are outside the traced `true`/`libs3` lists
  and add a traced mode with version needs and a PT_TLS object.

## Next step
Final head 6698e02c7 (code); jobs on it: start-writable-layout-clippy (clippy, static), -gate-4, -plants-4 (the RELRO order plant runs on the shipped profile: in the default profile .got does not cross a page in either order, so it survived in plants-1 and plants-3), -release-layout-4, and the counts (start-writable-layout-counts, on products of the same code). Wait for the jobs named in the hand-back; if a layout contract or window budget goes red, compare against base
products in ~/work/START-WRITABLE-LAYOUT/base on shiki.
