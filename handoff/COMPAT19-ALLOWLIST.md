# COMPAT19-ALLOWLIST handoff (after leg 2 of run 1; continue with the next step below)

Branch `task/compat19-allowlist` (from origin/next 913761575), head **cd9d5ccfb** (pushed, synced to the role).
Role shiki:~/w/sh1 (Haswell Xeon; RAM dir /mnt/zram/claude/COMPAT19-ALLOWLIST/). Brief:
~/state/briefs/COMPAT19-ALLOWLIST.md.

## Done
* e47fce252 (leg 1): the allowlist in ld.so. `crates/ld/src/exec_list.rs` (pure), `crates/boundary/src/ld/exec_stack.rs`
  (system calls), hooks in entry.rs, image.rs, link.rs (`start_rare`), dlopen.rs; refusal text names both dirs.
* d72ecbd02 (leg 2): tests `exec_stack_allowlist_{accepts,masked,untrusted,symlink,literal,secure,start,
  not_read_on_normal_start}` in crates/ld/tests/exec_stack.rs (each case in a user+mount namespace: overlay on /etc and
  /usr/lib, object on a tmpfs `$D/ns/obj`); WAYS keeps its trailing `\n` (leg 1 dropped it: every refusal test was red).
  Docs: records/compat/COMPAT-19.toml (amendment implemented, status text), differences fragment, docs/tunables.md,
  docs/install-packages.md (system flavour bullet), docs/release-notes.d/COMPAT19-ALLOWLIST.md, records D-27.102
  (design, SEC), D-27.103 (LD_DEBUG=execstack), D-27.104 (fail-closed details). D-27.105 was reserved, unused.
  Plants file handoff/COMPAT19-ALLOWLIST-plants.txt (18 plants, all `cargo test -p niji-ld --test exec_stack`).
* cd9d5ccfb (leg 2): xtask static's harness-contain refused the direct `unshare`. Added `contain::user_ids` to
  crates/core/tests/support/contain.rs (setpriv pdeathsig + `unshare --user --map-root-user --map-auto --mount --pid
  --fork --kill-child --mount-proc`: `contain::user` maps one id, so `--map-auto` cannot nest in it), its kill proof
  `a_killed_user_ids_run_leaves_no_process` in crates/core/tests/harness_containment.rs, inventory line in
  docs/testing/harness-containment.md; exec_stack.rs runs `contain::user_ids("sh")`.
* Job compat19-allowlist-check3 (head cd9d5ccfb): `cargo xtask precheck` green (static, clippy), exec_stack 13/13
  (no SKIP with --nocapture in t4), harness_containment 5/5.

## Jobs started on head cd9d5ccfb (shiki) - wait for them
* `compat19-allowlist-gate` (direct gate, `cargo xtask affected --run`), `compat19-allowlist-plants2` (dir
  /mnt/zram/claude/COMPAT19-ALLOWLIST/plants-2; copy its results.txt to handoff/COMPAT19-ALLOWLIST-plants.txt),
  `compat19-allowlist-count` (script ~/work/COMPAT19-ALLOWLIST/count.sh, copy in .scratch: builds origin/next's
  products from ~/wl/src/9137615... in /mnt/zram/claude/COMPAT19-ALLOWLIST/count-1/base, then `count: <prog> <base|head>
  instructions N faults N` lines, perf instructions:u + page-faults, ASLR off, median of 21, for pie0 (dynamic empty
  main) and dl0 (dlopen of a plain library)). Expect no change: the normal path only gained cold code.
* SUPERSEDED: compat19-allowlist-plants (stale head d72ecbd02, killed to sync), t1/t2 (WAYS newline), t5 (old tree).

## Decisions in force / rulings to ask
1. RULING NEEDED: debug variable = `LD_DEBUG=execstack` (or `all`), new public interface (recommend as built, D-27.103).
2. RULING NEEDED: "their directories" = fragment dir + the object's dir, ancestors not checked (recommend as built,
   D-27.104 (1)).
3. Local: fail-closed details D-27.104 (2)-(5); `contain::user_ids` as a new containment kind (test helper).
4. INFORMATIONAL: the resolved-path identity check (lstat dev/ino == fstat) has no deterministic black-box test (it
   guards a replaced or deleted object between open and check); no plant for it.

## Exact next step
1. `~/bin/jobwait compat19-allowlist-gate compat19-allowlist-plants2 compat19-allowlist-count` (over ssh, timeout
   600000) until done; fix any red (a SURVIVED plant: add the test case). Any code change: commit, sync, rerun.
2. After the gate ends (the full-profile build would clobber its products): §9 start-up checks, one job
   `compat19-allowlist-startup`: `cargo xtask test && NIJI_FULL_PROFILE=1 cargo xtask so && NIJI_FULL_PROFILE=1 cargo test
   -p niji --test hot_text_products`; then diff `target/product/fast/layout-bins.tsv` against base if it exists.
3. `cargo xtask precheck --jobs <labels> --head <sha>` on the role; write handoff/reports/COMPAT19-ALLOWLIST.json
   (impact: correctness/unblock "COMPAT-19 allowlist built; unblocks the versioned release"; perf from the count rows,
   measured true); commit plants results + report + this note; push; `ops handback-check COMPAT19-ALLOWLIST --head
   <sha> --jobs "..."` until 0; hand back. JOBS: gate, plants2, count, startup, check3 (all shiki).

## Do not redo
Design probes; the namespace setup (probed: overlay on /etc and /usr/lib works in `unshare -r` on shiki); the
`early`-trampoline idea; reading envp for LD_DEBUG at start; plain `cargo fmt --check` (the repo's style is checked
by precheck; plain rustfmt flags untouched files).
