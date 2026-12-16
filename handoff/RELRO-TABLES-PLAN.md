# RELRO-TABLES-PLAN handoff

Branch task/relro-tables-plan. Deliverable: docs/plans/RELRO-TABLES.md (plan only, no product code).

Measured on keke (Zen 1), next ae9d4078b, shipped profile: libc.so.6 RELRO span 28,888 B (7 written pages plus a read of the .dynamic tail = 8 faults), .data1 3 pages; stock 7 pages in its writable mapping. 90 % of relocated RELRO words are anonymous rustc string tables. Skylake-SP (mei) not measured: the written set depends only on the relocation table (no IRELATIVE); stated in the plan.

Decisions in force: none new (plan). Proposed stories S1-S5 in the plan section 3; S1 builds the shared string-pool primitive and the build guard.

Open: where the primitive lives (lowest crate usable by crates/kernel); whether rustc LLVM can emit relative switch tables (S3 probe).

Do not redo: the page map and archive attribution (scripts in the run scratch, keke ~/work/RELRO-TABLES-PLAN/: relpages.py, arscan.py, dump.py, faultpages.py; logs relro-tables-plan-{map,scan,dump,faults}).

Next step: coordinator cuts S1 (RELRO-STRPOOL-ERRNO) from section 3.
