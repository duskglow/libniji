---
order: 3320
---
area: `system` in the child of a `fork` made while another thread of the parent was inside `system`
libniji: The child starts with `SIGINT` and `SIGQUIT` as `fork` copied them (ignored), and with no `system` call counted: the parent's call does not exist in the child. The child's own `system` therefore ignores `SIGINT` and `SIGQUIT` while it waits and then restores the actions it found, as POSIX `system` specifies. No compatibility option: no program is known to rely on the reference's behaviour here.
glibc: The child starts with `SIGINT` and `SIGQUIT` ignored but still counts the parent's call, so its own `system` changes neither disposition: a handler the child installed runs while its shell runs.
decision: D-18.5
clauses: `s18_7_c_1`, `s18_7_t_0`, `s18_2_c_1`
