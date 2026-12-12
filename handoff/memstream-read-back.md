# MEMSTREAM-READ-BACK (libniji#34): handoff

Branch task/memstream-read-back, head 8dea05a4b (code + probe table). Role mei:~/w/s4.

## Done (leg 1)
- Probe (clean room, black box, glibc 2.39 on mei): new section `memstream_read_back` in
  `crates/core/tests/oracle/stdio_diff.c` (sizes 0/1/31/10000 x rewind/fseek SET/CUR/END/fsetpos x
  fread/fgetc/fgets/getline; open_wmemstream x fgetwc/fgetws; mid-buffer seeks; `rb_mixed` cases for
  past-the-end, write-after-read, flush; `scipy_messagestream`). The expected column is the host
  library's output (stdio_products.rs diff). Extra focused probe: scratch p2.c, mei:~/work/memstream-read-back/.
- Reference model (from probes) now implemented in `GrowStream` (`rd`, `rend`), `Backing::ends_input`
  (core stream.rs: a read of nothing does not set feof for a growing buffer), `grow_tell`, Cur seeks
  made absolute from ftell, flush extends the data to a position past its end, no publish at
  seek/rewind (only fflush/fclose, as the reference).
- `cargo test -p niji-products --test text stdio_behaviour_equals_the_reference` GREEN on mei after
  `cargo xtask so` (log mei:~/work/memstream-read-back/t2.log). Before the fix the section showed
  fread=0 etc.; scipy row prints `fread=31`.
- Flag #11805 (info): *ptr timing changed to match the reference (publish only at fflush/fclose).

## Next steps (exact)
1. Named test: add `scipy_messagestream_reads_back` to `crates/core/tests/s12_stdio_clauses.rs`
   using the existing memstream helper near line 244 (`x::open_memstream`): fputs 31 bytes,
   ftell==31, *ptr still NULL, rewind, fread(31)==31 and bytes equal; clear (rewind), write 7,
   ftell==7, rewind, fread==7. Name the clause (s12_3_c_*). Extend the file (no new file).
2. Check other tests that asserted publish at seek/rewind (grep `open_memstream` in
   crates/core/tests/s12_stdio_clauses.rs ~1074) - the gate shows them.
3. Decision: amend D-12.14 text (plan/07-decisions/s12-buffered-streams.md) with one sentence on
   read-back and publish timing; release-notes fragment `docs/release-notes.d/MEMSTREAM-READ-BACK.md`.
4. Plants in `docs/plants.md`: (a) Grow read returns `Ok(0)` (read-back disabled) -> caught by
   oracle + named test; (b) `ends_input` true for Grow -> oracle (eof=1 rows); (c) seek not keeping
   rend at pos 0 -> oracle wrwR. Run `cargo xtask plants` as job `memstream-read-back-plants`.
5. precheck, then gate job `memstream-read-back-gate` (`cargo xtask affected --run`), wait, fix.
6. INFORMATIONAL for the hand-back: none known beyond the flag.
