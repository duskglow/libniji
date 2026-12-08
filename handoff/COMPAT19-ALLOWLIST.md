# COMPAT19-ALLOWLIST handoff (final, leg 3 of run 1)

Branch `task/compat19-allowlist` (from origin/next 913761575). Code head **cd9d5ccfb** (all jobs ran on it); the
commits after it touch only handoff/. Role shiki:~/w/sh1. Brief: ~/state/briefs/COMPAT19-ALLOWLIST.md.

## Done
* e47fce252: the allowlist in ld.so. `crates/ld/src/exec_list.rs` (pure), `crates/boundary/src/ld/exec_stack.rs`
  (system calls), hooks in entry.rs, image.rs, link.rs (`start_rare`), dlopen.rs; every refusal names both dirs.
* d72ecbd02: tests `exec_stack_allowlist_{accepts,masked,untrusted,symlink,literal,secure,start,
  not_read_on_normal_start}` in crates/ld/tests/exec_stack.rs (user+mount namespace, overlay on /etc and /usr/lib);
  docs: records/compat/COMPAT-19.toml (amendment implemented), differences fragment, docs/tunables.md,
  docs/install-packages.md, release-notes fragment; decisions D-27.102, D-27.103, D-27.104.
* cd9d5ccfb: `contain::user_ids` (test containment kind) and its kill proof in harness_containment.rs.
* Jobs (shiki, head cd9d5ccfb), all exit 0:
  * `compat19-allowlist-gate`: 9593 passed, 0 failed, 0 SKIPPED, 20 suites.
  * `compat19-allowlist-plants2`: 18/18 CAUGHT (handoff/COMPAT19-ALLOWLIST-plants.txt).
  * `compat19-allowlist-count2`: pie0 422816 -> 421998 instr, dl0 532035 -> 529911, faults 130/165 unchanged.
  * `compat19-allowlist-startup`: xtask test, full-profile so, hot_text_products 39/39.
  * `compat19-allowlist-check3`: precheck (static, clippy).
  The first count job failed (rc 127, libc.so.6 is a pinned soname that RUNPATH never supplies); count2 uses
  LD_LIBRARY_PATH for both builds. layout-bins.tsv is the same as base apart from two LLVM hash suffixes.

## Rulings asked
1. `LD_DEBUG=execstack` as the debug variable (D-27.103): recommend as built.
2. "their directories" = the fragment's dir + the object's dir, ancestors not checked (D-27.104 (1)): recommend as built.

## Next step
None: handed back. If a review asks for changes, rerun the gate and plants (plants file above) on the new head.
