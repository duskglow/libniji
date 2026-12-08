---
order: 660
---
area: `argp` `ARGP_HELP_FMT` numbers above 65535 (`rmargin=65536`, `dup-args=70000`)
libniji: Reported and ignored, like any other invalid value.
glibc: Accepted.
decision: D-1.7 (gain: every column and margin stays in a range the layout handles, so a stray setting cannot make each help line pad out to a huge column); RULING NEEDED (COLD-REWRITE2-W-far-01-PROOF-4)
clauses: `s1_7_c_2`
