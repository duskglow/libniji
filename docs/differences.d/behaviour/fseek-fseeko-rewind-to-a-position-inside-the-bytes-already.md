---
order: 300
---
area: `fseek`/`fseeko`/`rewind` to a position inside the bytes already read ahead
libniji: Keeps the buffer, as glibc, once the stream knows its descriptor offset (learnt from an earlier successful seek; the first seek after open takes the full path, as in glibc): a `SEEK_SET` or `SEEK_CUR` target in `[window start, window end]` moves the read pointer, drops pushback, clears end of input, and puts the descriptor back at the window end with one `lseek` whose result is not used; bytes changed in the file meanwhile are not seen. Remaining differences: a `SEEK_END` target inside the window takes the full seek (re-reads); a target exactly at the window end stays in the window (glibc takes the full seek; same data); a failing `lseek` there leaves `errno` alone.
glibc: Keeps the buffer for `SEEK_SET`, `SEEK_CUR` and `SEEK_END` targets inside it, also on `rewind`; the descriptor ends at the window end even when the caller moved it (probes dd0c23abfd60, 618b6ba7b16a, 8794cec5178f and a seccomp lseek/read probe, STDIO-SEEKWIN).
decision: SPEC DEVIATION by owner ruling 2026-10-10 (D-12.22); the spec-literal behaviour is COMPAT-5
clauses: `s12_8_c_1`, `s12_8_c_4`
