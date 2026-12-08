---
order: 650
---
area: `argp` option with key `':'` or `'-'` listed first among the short options
libniji: Diagnostics for invalid options are printed; `-` is an option (`-a-`) and operands are permuted as usual. `-:` and `-;` are invalid options, as in the reference, though help and usage list them.
glibc: A leading `:` is read as getopt's no-diagnostics character (invalid options print only the `Try` line); a leading `-` is read as the in-order character (`-` is an invalid option, operands come in order).
decision: D-1.7 (as owner ruling #458 for `'+'`; gain: correctness, the declared option works and errors are reported; compat flag: none yet, placeholder)
clauses: `s1_7_c_0`
