# NATIVE-LD-TAG-SAYS-STALE (backlog #128, #7456): premise gone

Branch: task/native-ld-tag-says-stale. No code change; the only commit adds this note and the report.

## Evidence
- df5f2c17f "Rebuild niji-boundary only for the csys files it compiles" (PRODUCT-BUILD-BOUNDARY-ONCE, on origin/next
  since 12-08; D-27.101 (3)) already closes the gap:
  - `xtask/src/so.rs` `build_native_ld` calls `products_of_this_tree(target/niji/libc.so.6, build_tag(root))` before
    any cargo build: the same function `run_ldso_trace` (ldso-trace) calls. The check is shared, not copied.
  - The message names the product (the libc.so.6 path), this tree's tag, D-27.22 and the rebuild command
    (`cargo xtask so`).
  - Test `so::tests::ldso_trace_takes_only_products_of_this_tree` covers both paths: a stale-tag libc.so.6 gives the
    message and `build_native_ld` errors before `target/product` exists (catches a revert of the call: without it,
    the build starts and the error is a different one); a fresh tag passes the check.
- Run on mei role s4 (label native-ld-tag-says-stale-gate, kind test, tree of origin/next 611a2680a):
  `cargo test -p xtask --bin xtask ldso_trace_takes_only_products_of_this_tree`: 1 passed.
- Coordinator accepted premise gone (flag #9985).

## Open
- Minor, not done: the message names the expected tag but not the tag the stale libc.so.6 carries. Worth adding only
  if an agent reports needing it.

## Next step
None. Do not redo this story.
