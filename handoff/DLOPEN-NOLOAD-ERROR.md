# DLOPEN-NOLOAD-ERROR(-2): what RTLD_NOLOAD reports for a file that is not loaded

Branch task/dlopen-noload-error-2 (continues task/dlopen-noload-error; origin/next merged in at d5ff935be).
Code head 795016946. Role shiki:~/w/sh3. Leg 2 fixed code review CR-DLOPEN-NOLOAD-ERROR-R1's two blocking items.

## Rule in force (D-27.120, measured; D-27.119 agrees)
Probe tools/probe/dl/noload (reference vs libniji, shiki). Rows K1-K21 open one crafted file per refusal kind in a
fresh child, with and without RTLD_NOLOAD. Under RTLD_NOLOAD the reference gives the plain text for:
- a missing file, a too-long name (nametoolong rows 6, 13, 18), a directory, a file that is not ELF;
- each fault of the ELF header or of reading the program header table (K1-K12).
It gives NULL with no text, and clears a pending text, for everything checked after that: no or misaligned
PT_LOAD, no PT_DYNAMIC, ET_EXEC, PIE, an executable stack, a valid object (K14-K20, N3, N4). The same holds for
e_ehsize 0 and p_align 3, which it loads (K13, K21).
libniji: `niji_ld::dlopen::noload_fault` (Elf::parse only; Malformed counts as "not loaded") feeds
`noload_answer` in crates/boundary/src/ld/dlopen.rs. Load policy (COMPAT-19 acceptance, the shadow-stack
refusal) is never asked under NOLOAD. The merge kept `Found::TooLong` and `Found::NotLoaded`; the only no-text
arm in load_set is NotLoaded. Probe after the change: every NOLOAD row matches the reference.
Tests: checks 22, 220-241 of s27_1_c_1_dlopen_loads_and_refuses_with_texts.
Plants: handoff/DLOPEN-NOLOAD-ERROR-2-plants.txt (4) and the leg-1 file.

## Jobs (shiki)
dlopen-noload-error-2-gate (795016946, rc 0, 721 passed; later commits touch handoff/ only), dlopen-noload-error-2-plants-2 (4 plants). SUPERSEDED: dlopen-noload-error-2-plants (3 CAUGHT, 1 WARN-NO-MSG: noload-header-silent is caught first by check 222, the non-ELF file, not 224; msg fixed). Evidence only: dlopen-noload-error-2-probe1..4.

## Do not redo
Probe rows (N, S, I, A, K), the fix, tests, D-27.119/120, the spec note, the release note, the merge of next.

## Open / not this story (INFORMATIONAL)
- S4: dlvsym(h, "gaps_fn", "NOVER_1") on an object with no version info: the reference returns the symbol,
  libniji fails. A separate parity row.
- crates/ld/tests/dlopen.rs on next reuses check numbers 13-16 (the too-long checks and the older text checks),
  so an exit code of 13-16 is ambiguous. Renumber in a test-only change.
- Not probed: the shadow-stack refusal (needs the shadow stack on), PN_XNUM, a header table that overlaps the
  ELF header. libniji follows the same rule for them (no text under NOLOAD).

## Next step
If the jobs have not ended: `ssh shiki '~/bin/jobwait dlopen-noload-error-2-gate dlopen-noload-error-2-plants-2'`
(the gate must be rc 0; plants 4/4 CAUGHT). Then
`ops handback-check DLOPEN-NOLOAD-ERROR-2 --head <sha> --jobs "shiki:dlopen-noload-error-2-gate, shiki:dlopen-noload-error-2-plants-2"`.
