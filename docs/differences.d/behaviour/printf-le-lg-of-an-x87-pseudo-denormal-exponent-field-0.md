---
order: 2950
---
area: `printf` `%Le`/`%Lg` of an x87 pseudo-denormal (exponent field 0, explicit integer bit 1)
libniji: The value the Intel SDM gives that encoding (the exponent read as 1): `3.446156e-4932` for the validation case.
glibc: `8.405258e-4934`. C says nothing of non-canonical encodings.
decision: §12.6 (C is silent)
clauses: `s12_6_c_2`
