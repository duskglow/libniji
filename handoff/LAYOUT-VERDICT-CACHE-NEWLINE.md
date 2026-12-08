# LAYOUT-VERDICT-CACHE-NEWLINE

Branch task/layout-verdict-cache-newline. Change: xtask/src/layout_verdict.rs stores ok lines with backslash, LF and CR
escaped (entry format "niji layout verdict 2"); read-back unescapes. Version 1 entries have another magic: a miss,
overwritten by the next pass. Key and invalidation unchanged.

Evidence (keke r2): unit test a_multi_line_ok_verdict_round_trips; plants 4/4 caught; direct gate 821 passed.
Release (NIJI_FULL_PROFILE=1, traced) `cargo xtask so`: stored ad30f56... with no "could not store" line (before: that
line on every release build). `cargo xtask layout-check target/niji`: miss 13.8 s, then hit 0.87 s.
Decisions: none needed beyond the format version. Next step: none; land.
