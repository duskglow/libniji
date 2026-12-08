---
order: 640
---
area: `argp` option with key `'+'` listed first among the short options
libniji: `-+` is an option and operands are permuted as usual.
glibc: The `+` is read as getopt's order character: `-+` is an invalid option and the first operand ends the option scan.
decision: D-1.7 (owner ruling #458; gain: correctness, the declared option works)
clauses: `s1_7_c_0`
