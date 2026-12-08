---
order: 100
---
area: `strcoll` on digit and punctuation runs (en_US.UTF-8 and other locales with collation tables)
libniji: Orders exactly as `strcmp` of the two `strxfrm` keys (POSIX requires `strcoll` and `strxfrm` to agree).
glibc: Disagrees with its own `strxfrm` for some pairs where digits and punctuation meet at a position-level tie (for example `z3.h` against `z3++.h`): 68,836 of 29.8M tested pairs (STRCOLL-PUNCT-2). Visible as a different `ls -l` order in the validation workload `ls-l-enUS`, allowed there by `validation/wl_known_diffs.tsv` (fingerprint `20:4c9756b03421`).
decision: D-4.42 (owner ruling 2026-10-09: POSIX wins; spec = POSIX != glibc); restoring glibc's order is COMPAT-2
clauses: `s4_3_g_0`, `s4_4_c_0`
