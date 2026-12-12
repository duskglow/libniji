# DLOPEN-NOLOAD-ERROR: an RTLD_NOLOAD miss with a cause keeps its dlerror text

Branch task/dlopen-noload-error, fix head a51de32a1 (+ this handoff commit). Role mei:~/w/s1 (synced at a51de32a1).
Jobs started on a51de32a1 (mei): dlopen-noload-error-gate, dlopen-noload-error-plants (plants-1 dir under
/dev/shm/claude/DLOPEN-NOLOAD-ERROR). SUPERSEDED: dlopen-noload-error-probe1 (the probe run, evidence only).

## Rule in force (coordinator note 12:02Z agreed: the reference's rule, no difference row, no ruling)
Probe tools/probe/dl/noload (reference vs niji, mei): under RTLD_NOLOAD the reference gives the normal text for a
missing file (N1, N2, N5, N8, N10, N12), a non-ELF file (N6) and a directory (N7); a valid file that is not loaded
gives NULL with no text and clears a pending one (N3, N4); LM_ID_NEWLM|NOLOAD gives no text (N11). Before the fix,
libniji gave no text for every NOLOAD failure. Now `candidate` runs the header and dynamic checks under NOLOAD and
returns `Found::NotLoaded` only for a file that passes them; every other miss goes through `fail_text`.
dlsym, dlvsym, dlinfo and dladdr (S1-S5, I1, A1, A2): no silent failure in libniji. dladdr sets no text and leaves a
pending one in both (dladdr(3) documents this).

## Remaining (exact next steps)
1. Decision record: `ops reserve --story DLOPEN-NOLOAD-ERROR D-27` and write records/decisions/D-27/D-27.<n>.toml
   (same shape as D-27.118). Body: the rule above, the probe rows, the test checks 220-222, and the plants file. Also
   amend spec/behaviour/dynlink.md lines 56-63 ("RTLD_NOLOAD of an unloaded object returns NULL with no text"),
   which must read "a valid file not loaded"; and add docs/release-notes.d/DLOPEN-NOLOAD-ERROR.md.
2. Wait: `ssh mei '~/bin/jobwait dlopen-noload-error-gate dlopen-noload-error-plants'`. Plants must be 2/2 CAUGHT
   (checks 220 and 221). If a plant's `lit:` pattern does not match, fix the pattern, not the code.
3. After the record commit: sync, rerun gate (new label -2) on the final head, then precheck, handback-check, report json.

## INFORMATIONAL (not this story)
S4: dlvsym(h, "gaps_fn", "NOVER_1") on an object with no version info: the reference returns the symbol,
libniji fails with `undefined symbol: gaps_fn, version NOVER_1`. A separate parity row.
