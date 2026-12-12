# DLOPEN-NOLOAD-ERROR: an RTLD_NOLOAD miss with a cause keeps its dlerror text

Branch task/dlopen-noload-error. Fix a51de32a1; record 75b365e36 (D-27.120, spec note, release note); plant-pattern
fix a26e0e140 (+ this handoff commit). Role mei:~/w/s1 synced at a26e0e140.
Jobs (mei): dlopen-noload-error-gate (a51de32a1, rc 0), dlopen-noload-error-gate-2 and dlopen-noload-error-plants-3
(gate-2 on a26e0e140; plants-3 on the plants-file fix, dir /dev/shm/claude/DLOPEN-NOLOAD-ERROR/plants-3). SUPERSEDED: dlopen-noload-error-plants (plants-1: the
plants file split on a bare ` | ` inside both patterns, baseline rc 2; patterns fixed, code unchanged), dlopen-noload-error-plants-2 (noload-miss-silent hit check 10: it silenced every missing file; now NOLOAD only),
dlopen-noload-error-probe1 (probe run, evidence only).

## Rule in force (D-27.120; coordinator note 12:02Z: the reference's rule, no difference row, no ruling)
Probe tools/probe/dl/noload (reference vs niji, mei): under RTLD_NOLOAD the reference gives the normal text for a
missing file (N1, N2, N5, N8, N10, N12), a non-ELF file (N6) and a directory (N7); a valid file that is not loaded
gives NULL with no text and clears a pending one (N3, N4); LM_ID_NEWLM|NOLOAD gives no text (N11). libniji now
matches: `candidate` runs the header and dynamic checks under NOLOAD and returns `Found::NotLoaded` only for a file
that passes them. dlsym, dlvsym, dlinfo, dladdr (S1-S5, I1, A1, A2): no silent failure in libniji. Tests: checks
220-222 (and 22) of s27_1_c_1_dlopen_loads_and_refuses_with_texts. spec/behaviour/dynlink.md amended to match.

## Do not redo
Probe, fix, tests, D-27.120, spec amendment, release note.

## Status
DONE: gate-2 rc 0 (643 passed), plants-3 2/2 CAUGHT (220, 221), precheck GREEN on ccbe7d3cf.

## Next step (if this leg did not finish)
`ssh mei '~/bin/jobwait dlopen-noload-error-gate-2 dlopen-noload-error-plants-3'`: plants must be 2/2 CAUGHT.
Then `ops handback-check DLOPEN-NOLOAD-ERROR --head <sha> --jobs "dlopen-noload-error-gate-2, dlopen-noload-error-plants-3"`.

## INFORMATIONAL (not this story)
S4: dlvsym(h, "gaps_fn", "NOVER_1") on an object with no version info: the reference returns the symbol,
libniji fails with `undefined symbol: gaps_fn, version NOVER_1`. A separate parity row.
