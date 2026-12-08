---
order: 40
---
area: `ldd` on any operand, including a program whose `PT_INTERP` names another loader
libniji: Lists through libniji's loader in list mode and never runs the operand's code or another interpreter; for another loader's program it lists by libniji's rules and says so on standard error. `-d`, `-r`, `-u` are refused with a message until DL-10. No compatibility option (the decision gives the reason).
glibc: Lists the program as described in ldd(1).
decision: D-31.7
clauses: `s31_3_c_2`, `s31_3_i_1`
