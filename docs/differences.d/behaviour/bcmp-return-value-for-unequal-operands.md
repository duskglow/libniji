---
order: 90
---
area: `bcmp` return value for unequal operands
libniji: 0 when equal, exactly 1 otherwise: `bcmp` uses the equality kernel of `__memcmpeq` (D-4.41). The spec says `bcmp` reports only equal or not equal (§4.3).
glibc: Returns the `memcmp` order (sign of the first differing byte pair); a program that reads the sign differs.
decision: D-4.43; COMPAT-1
clauses: no clause ID (§4.3 return value)
