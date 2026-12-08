---
order: 750
---
area: `open_memstream` / `open_wmemstream` write that cannot grow the buffer (`ENOMEM`)
libniji: The write is short with `ENOMEM` and the error indicator is set, following POSIX's rule that a write error sets it. Gain: the lost output is visible to a final `ferror` or `fclose` check, not only to the write's own result. Kept by coordinator ruling #2066.
glibc: Differs in the error indicator only (the flag COMPAT-16 is registered to restore the reference's result).
decision: D-12.3, COMPAT-16 (#2066, MEMSTREAM-FERROR-ROW)
clauses: `s12_3_c_2`; pinned by `open_memstream_out_of_memory_sets_the_error_indicator` in `crates/core/tests/enomem_stream_grow.rs`
