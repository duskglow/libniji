# RELRO-STRPOOL-LEGACY (RELRO plan S4)

Branch: task/relro-strpool-legacy. Head: see the hand-back.

## Done
- T7: `signal_compat::DESCRIPTIONS` and `ABBREVIATIONS` are now build-time sources for the pools `Descriptions`
  and `Abbreviations` (shared `niji_kernel::strpool`: `const_column!`, `c_text`, `str_pool!`; no new helper).
  `sigdescr_np`, `sigabbrev_np`, `psignal`, `psiginfo` and `strsignal` read the pools. The exported
  `sys_siglist`, `_sys_siglist` and `sys_sigabbrev` (crates/boundary/src/data.rs) point into the pool text, built
  by a const fn generic over the pool.
- psiginfo's seven `si_code` text tables (ILL, FPE, SEGV, BUS, TRAP, CLD, POLL) are now one pool `Codes` plus
  `CODE_RANGES` (signal, first row, count). They also dropped the `match` that picked a table by signal.
- T8: regerror's `MESSAGES` (17 rows, crates/core/src/pattern/regex.rs) is the pool `Messages`.
- `LIBC_RELRO_STRING_WORDS` 327 -> 262 (-65 words: 32 + 17 + 8 + 8). It is the same count as the plan's prediction.
- RELRO, release build on the role host: GNU_RELRO 0x5000 -> 0x4000 bytes (20,480 -> 16,384; 5 -> 4 pages).
  `LIBC_RELRO_PAGES` is still 5. I did not lower it because the brief did not ask for that. The plan expected
  no page from S4 alone, so it needs checking against the guard's own map (first relocated page to the end of
  `.dynamic`) before it is ratcheted.

## Not done (left on purpose)
- herror's `H_ERRLIST` (5 rows), fmtmsg `STANDARD` (5), mnttab `TYPES` (5) and catopen's `DEFAULTS` (4): each is
  under the guard's 8-relocation threshold, so they are not in `LIBC_RELRO_STRING_WORDS`. `h_errlist` is an
  exported ABI object built from `H_ERRLIST`. Converting it works the same way as `sys_siglist` (a const fn over
  the pool). It saves about 19 words.
- Note: a pool's `TEXT` is an associated const, so its copy in crates/boundary and its copy in crates/legacy can
  be different allocations. `sys_siglist[i]` and `sigdescr_np(i)` hold equal text but not always the same
  address. The test compares the text.

## Tests
- legacy `pool_tests`: every row of the three pools reads back as its source; sigdescr/sigabbrev for all 1..31
  and out of range; the si_code texts at each signal's first and last code and one past each end.
- core `pooled_messages_equal_their_source`: regerror's pool against its source, and the unknown code.
- boundary s20_signals_symbols `sym_sys_siglist`, `sym__sys_siglist`: every entry 1..31 equals strsignal's text.
- Plants: handoff/RELRO-STRPOOL-LEGACY-plants.txt, 5 plants, all caught (dropped row, off-by-one offsets, past-end).

## Next step
S3 (switch tables). Then check whether `LIBC_RELRO_PAGES` can be lowered to 4.
