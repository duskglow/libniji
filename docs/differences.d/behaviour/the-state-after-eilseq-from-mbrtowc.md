---
order: 2840
---
area: The state after `EILSEQ` from `mbrtowc`
libniji: The initial state (§6.2 for a NULL `s`; C17 7.29.6.3.2 leaves it unspecified).
glibc: The partial character stays in the state (`mbsinit` false).
decision: spec §6.2 (validation T18; RULING NEEDED R5)
clauses: `s6_2_c_1_4`, `s6_2_f_2`
