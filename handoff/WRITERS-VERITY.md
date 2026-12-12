# WRITERS-VERITY (TF-7): handoff

Branch task/writers-verity, head b6e33e547 (pushed). Role: sh4 on shiki.

Done (nothing compiled or run yet):
- `Sys::fsverity_enable(fd, hash_alg, block_size)` in crates/kernel (sys.rs, uapi.rs: FsverityEnableArg, FS_IOC_ENABLE_VERITY 0x40806685, STATX_ATTR_VERITY) and crates/boundary/src/sys.rs.
- `seal()` in crates/ld/src/ldconfig/sysfs.rs, called by replace_file after fsync; EOPNOTSUPP/ENOTTY/EINVAL tolerated.
- Test `k_replace_file_seals_under_fs_verity_where_supported` in crates/boundary/tests/appendix_a_primitives.rs (Faulty injection; the verity half is skipped with a printed reason, R6).
- D-X.253 record in plan/07-decisions/x-implementation-decisions.md (design doc docs/plans/TRUSTED-FILES-DESIGN.md is not on origin/next; brief used instead).
- Plants: handoff/WRITERS-VERITY-plants.txt (3 plants; unverified syntax).

Next steps:
1. Sync to the role and `cargo xtask precheck`; fix compile errors (a Sys-trait addition may need other lists updated, e.g. appendix A symbol/method coverage tests, xtask lists).
2. `cargo xtask affected --run` (job label writers-verity-gate), plants (writers-verity-plants).
3. Instruction counts of ldconfig/localedef before/after vs origin/next products (R2/cost); no read-time cost expected.
4. Report json handoff/reports/WRITERS-VERITY.json, `ops handback-check`.
