---
order: 1750
---
area: `fclose` of a seekable input stream on a descriptor after a partial read (§12.3)
libniji: The unread read-ahead is given back: the descriptor's offset is the stream's position (10 after reading 10 of 100 bytes), so a duplicate of the descriptor goes on where the stream stopped, as POSIX `fclose` says. A reading cookie stream drops its read-ahead and calls no seek hook.
glibc: The descriptor's offset is the end of the read-ahead (100).
decision: D-12.34 (POSIX `fclose`; ruling #7286). Compatibility option COMPAT-39 (registered).
clauses: `descriptor_close_after_partial_read_gives_read_ahead_back` (`crates/core/tests/stdio_short_io.rs`); `no clause ID` (no spec clause names `fclose`'s give-back)
