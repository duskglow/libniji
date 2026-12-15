# ORACLE-BUILD-RACE

Branch task/oracle-build-race, code head fee549299 (the gate ran on the commit before it; the only later change is the
plants file), plus this note and the report.

Cause: crates/products/tests/image/heap_meta_products.rs had a builder of its own that ran `cc -o <final name>` in
place into target/test-oracles. The shared builder (crates/core/tests/support/oracle.rs: private name, rename onto the
final name, per-name flock, content stamp) already did the right thing but this file did not use it. The module also
runs twice per train (PASS2_PRODUCTS), so two processes can run and relink the same name.

Decision (one rule, in the shared helper): every shared oracle is built through support/oracle.rs. heap_meta_products
now calls oracle::build_pair (programs), oracle::build (the vm_size_at_exit preload) and oracle::build_quiet (the
reference build); s02_diagnostics_clauses's errno_owned_niji, the only other fixed-name raw link into
target/test-oracles, does the same. hot_text_products and the s01/s02/s12 conformance runners already use
per-process names.

Proof: gate ORACLE-BUILD-RACE-gate rc 0 (3 targets); ORACLE-BUILD-RACE-repeat: 30 of 30 runs of
niji-products::heap_meta_products ok; plant oracle-write-in-place (helper writes the final name) CAUGHT by the new test
oracle_freshness::a_program_being_run_is_never_rewritten_in_place (ORACLE-BUILD-RACE-plants2).

Not done: a plant that reverts heap_meta_products' own link to in-place under the repeat job. The repeat runs are
sequential, so no two processes use one name at once, and 30 runs exceeded the 600 s plant baseline limit (first plants
run, ORACLE-BUILD-RACE-plants, rc 2). The helper plant covers the mechanism. A static check that forbids a raw
`cc -o` into target/test-oracles in tests (so a new test cannot bypass the helper) would make this correct by
construction; not written (budget), recommended as a follow-up.

Next step: none for this story.
