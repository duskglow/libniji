# STATIC-ARCHIVE-SPLIT handoff (leg 1)

Branch `task/static-archive-split` (stacked on `task/xtask-split-5`; sync with `--base origin/task/xtask-split-5`).
Role mei, role s3. Base products (merge base 3bda6a11e, job `static-archive-split-base-so`, kind baseline) saved on mei
in the role host's `work/static-archive-split/base/` (target/niji copy).

## Done

- Premise holds: the base `libc.a` has 367 members, one Rust object `c-*.rcgu.o` (16 573 sections, 1 COMDAT group,
  2 retained sections: `__niji_thread_db` and the link edge; plus `.llvmbc`/`.llvmcmd`, skipped).
- `xtask/src/arsplit.rs` (D-X.242, record written): splits that object into one member per allocated section
  (9 719 members, about 7 000 cross-member `__niji_split.<sec>.<off>` names, 7 352 FDEs moved), run last in
  `finish_staged` (xtask/src/so/archive.rs) after the anchors; libc.so.6 is unchanged. The build re-reads every
  member and checks it against the object. Unit tests: `cargo test -p xtask --bin xtask arsplit::` (3, green),
  including a real static link that must drop an unreached function and run.
- Fixed in leg 1: proxies for SHF_MERGE section-symbol references (the trace caught "/dev/log" read as "/log").
- Plants file: `handoff/STATIC-ARCHIVE-SPLIT.plants` (4: drop a cross-member reference, lose an FDE, drop the
  kept edge, drop .note.GNU-stack), not yet run.

## Open (exact next step)

1. `cargo xtask so` (job `static-archive-split-so2`) fails only the layout contracts: `WINDOW-BIN-BYTES` (windows
   per mode fast: locale 3/2, tool 3/2) and the STARTUP-DATA-WINDOWS page report (2 ro windows, 8 rw pages; base 1
   and 6). The split build counts 851 start-up objects and 155 functions where the base counted 103 and 102: first
   check whether the layout checker (grep `WINDOW-BIN-BYTES` / `STARTUP-DATA-WINDOWS` in xtask/src/layout*.rs)
   names addresses by every symbol, so the `__niji_split.*` aliases of local objects count as objects or move a
   function's attribution. If they do, the checker should skip `crate::arsplit::PROXY_PREFIX` names (or the
   proxies could be left out of the program's symbol table). If the windows really grew, compare the static probes'
   link maps base vs split (`-Wl,-Map`) for the start-up functions: §9 applies (start-up faults must not get worse).
   Logs on mei (jobrun log dir): `static-archive-split-base-so.log`, `static-archive-split-so2.log`.
2. Then sizes: the leg-1 scratch script `sizes.sh` (story scratch dir; install it in the role host's `work/static-archive-split/`
   on mei and run as a jobrun `test` job): empty/probe text default vs gc, base vs new, faults and instructions.
   Kit programs: `validation/wl_count.sh` (counts job; relinks the kit against new and base products).
3. Gate (`cargo xtask affected --run`), plants (`cargo xtask plants handoff/STATIC-ARCHIVE-SPLIT.plants`), §9
   start-up checks, release note `docs/release-notes.d/STATIC-ARCHIVE-SPLIT.md` (static programs are smaller).

Do not redo: the ELF splitter design and its checks. The split is kept after the finishing steps on purpose
(D-X.242).
