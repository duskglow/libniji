# RECORDS-FLAGS-ROWS handoff

Branch task/records-flags-rows. Gate job records-flags-rows-gate2 (keke, 792 tests ok, static ok) ran on the content head;
the last commit after it adds only this handoff and the report.

Done:
- COMPAT-44 (wide-stream byte operations, STDIO-WIDE-BYTE-READS), COMPAT-45 (`__names[LC_ALL]`) and COMPAT-46
  (D-31.31, the C.UTF-8 localedef source) are records in records/compat/, registered, not implemented. The brief
  named two rows; the `__names` row needed a third id.
- The decision rows of the two existing differences fragments name their flags.
- New fragment docs/differences.d/behaviour/locale-struct-names-lc-all.md; decision D-7.25 (records/decisions/D-7/).
- Spec: App. D.2.2 gencat order is the reverse of the order the source first named the sets (the old text said
  descending set number); 31.12 gets the `*standard input*` name for stdin diagnostics (also for /dev/stdin).

Probes (stock glibc 2.39 on keke): `__names[6]` is "C" for newlocale(LC_ALL_MASK, C / C.UTF-8 / en_US.UTF-8); null for a
mixed object and duplocale(LC_GLOBAL_LOCALE). gencat: sets named 5,1,3,9 are stored 9,3,5,1; messages ascending;
several input files continue the naming order. Stdin diagnostics: `*standard input*:2: unknown directive ...`, rc 1.

Not done: no code for gencat (libniji's own gencat order was not checked against the corrected rule; the spec text
changed, a clause test may be wanted) and no flag implemented. The compat-flags.md and 07-decisions tables are
generated: the train regenerates them.
