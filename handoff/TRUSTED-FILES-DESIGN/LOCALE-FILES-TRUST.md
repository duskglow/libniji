# LOCALE-FILES-TRUST: TF-5 of TRUSTED-FILES-DESIGN

Id: LOCALE-FILES-TRUST
Kind: code
Size: S
Stacks-on: TRUST-REPORT
Premise: docs/plans/TRUSTED-FILES-DESIGN.md (D-X.253 proposed; owner rulings R1-R6 in its section 8 decide whether this story runs as written). Design section: 2 F4-F6, 5.
Clean room: kernel interfaces from their documentation only; no other C library as reference.

## The change

The locale archive and per-locale files (boundary/src/locale.rs Glue::map) through the verdict (the fstat is there already); Ignored takes the existing not-installed path; LOCPATH files owned by the real user are accepted in plain processes. State in the commit what setlocale returns for each case.

## Proof

Archive mode 0666, bad magic, offsets out of range; an LC_CTYPE owned by another user under LOCPATH -> as with the file absent, one record each.
Plants through `cargo xtask plants` on each new clause.

## Cost

setlocale rows, user instructions (no added system call).
