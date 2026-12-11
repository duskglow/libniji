# LAYOUT-DYN-TRACE: libc.so.6's hot group from a dynamic trace at build (leg 1 of 2: WIP)

Branch `task/layout-dyn-trace`, stacked on `task/hot-tracer-int3-2` (9cb5103a6). Role keke:~/w/n1.

## Design (in the code, WIP commit)

- libc.a keeps libc's static list: nothing it reads changes (brief point 3).
- `tools/hottext/trace_gdb.py`: `HOT_TEXT_LIB=<libc.so.6>` mode. Each run stops at `starti`, then at the
  interpreter's link-map events (`set stop-on-solib-events 1`) until the library has a mapping at offset 0. The
  tracer rebases on that mapping and arms as for `HOT_TEXT_LDSO`. Output is offsets, so the names are the
  library's. `HOT_TEXT_CLASS_FREE=1` skips the "classes differ" check for the empty main.
- `tools/hottext/ldso_trace.sh` (it already runs dynamic programs with this build's ungrouped interpreter):
  - It also traces libc.so.6's functions in `./true` and in `./tool <dir>`. `tool` is the new
    `tools/hottext/dyn_tool.c`, ls-shaped, over a fixed 12-file directory made before any trace runs.
  - It checks the libc `true` trace again under the slow-clock and 1-node runs.
  - It writes `libc.dyn.{true,tool}.names` into the lists directory.
- `xtask/src/hottext.rs`:
  - `so_lists()` builds libc.so.6's list and signatures from libc's list, then the dynamic-only keys in tier
    `dynamic` (added to TIERS). Every key a dynamic trace ran gets `dyn-<mode>` added to its signature.
  - Unit test `so_lists_add_dynamic_keys_after_libc_and_tag_signatures` passes on keke.
- `xtask/src/so.rs`:
  - `finish_archive` is split into `lay_out_archive` (group, start-up read-only data, link edges) and
    `finish_staged`.
  - The libc chain records the main libc.so.6 link's arguments (`LibcRelink`).
  - After `run_ld`, `relayout_libc_so` runs:
    1. It writes `target/product/<p>/libc-so/{hot-text.list,hot-text.signatures}`.
    2. It lays out a copy of `hot-text.pre-group.a` with them. The plan goes to `libc-so/layout-bins.tsv`.
    3. It weakens the copy as `libc-so-input.a` is weakened and replays the link with that input.
    4. It reruns the placement-sensitive checks, then publishes `target/niji/libc.so.6` (phase `libc-dyn-layout`).
  - Stale `libc.dyn.*` and `libc-so/` are removed at `run_ld` start.
  - Deviation from the brief, stated: the dynamic programs run against the libc.so.6 linked from the static
    list, not a third, ungrouped link. Which functions run does not depend on where they are placed. This
    saves a link and keeps the traces in the step that already has the ungrouped interpreter.
- `xtask` compiles on keke (`cargo test -p xtask --bins -- hottext::tests::so_lists`: 1 passed). Clippy and
  static have NOT run yet.

## Blocker found (fix first)

The trial run fails: `ssh keke '~/bin/jobrun --script ~/work/LAYOUT-DYN-TRACE/trytrace.sh <label> probe' < trytrace.sh`
(the script is in the scratch dir and on keke). The probes `ldso_trace.sh` links (`-Wl,-rpath,$work`, DT_NEEDED
`libc.so.6`, which is libc.so.6's soname) do not start under libniji's ld.so: "libc.so.6: cannot open shared object
file", rc 127. `dbg.sh` (in ~/work/LAYOUT-DYN-TRACE on keke) shows the same from /tmp and from $HOME, with and
without `env -i`. So RUNPATH is not used for it.
**INFORMATIONAL (likely, verify):** the build's existing interpreter traces (`ldso.true.names`,
`ldso.libs3.names`, LAYOUT-LDSO-ORDER) then trace a failed start, not a full one. The products' libc.so.6 has
DT_SONAME `libc.so.6`; the header comment of ldso_trace.sh assumes it has none.

## Exact next step

1. Read `crates/ld/src/search.rs` (RUNPATH/RPATH handling). Make the probes load `$work/libc.so.6`: honour the
   intended search, or pass `LD_LIBRARY_PATH=$work` as one of run_traced's env words. If the loader is wrong,
   that is a libniji loader bug: report it, do not hide it.
2. Re-run `trytrace.sh`. Check that `libc.dyn.true.names` starts at `__niji_libc_early_init` and that the tool
   trace's classes differ.
3. Run `NIJI_FULL_PROFILE=1 NIJI_SO_CACHE=0 cargo xtask so` in the role. Compare the `step:` lines with the base
   build (job `layout-dyn-trace-base-so`, base head 9cb5103a6: trace-at-build 87.5 s, trace-at-build-ldso 21.2 s,
   libc-link 5.7 s, total 821.0 s; keke load ~40). The base products and lists are in
   `/dev/shm/claude/LAYOUT-DYN-TRACE/{base,base.lists}` on keke.
4. The 18-program table, before and after: the tools of LAYOUT-STARTUP-EXPORTS-HOT, copied (read-only) into
   `/home/claude/w/.scratch/LAYOUT-DYN-TRACE/tools/`. Adapt `measure.sh` to keke (`/dev/shm`, a short interp path
   such as `/tmp/ldyt/ld.so`) and run it on base and on the branch products.
5. Run clippy and static. Write plants for the 4 behaviours (so_lists tagging, lib_base rebase, the
   `__niji_libc_early_init` check, relayout publishing). Run the gate, plants, counts and §9's `hot_text_products`.
   Write a D- row via `ops reserve`, update ldso_trace.sh's header comment, and add a release note.

## Not to redo

The base build and snapshot (above). The predecessor's base table (af9a58a2f) is stale: re-measure on this base.
