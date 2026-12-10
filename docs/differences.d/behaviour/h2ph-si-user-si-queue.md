---
order: 3310
---
area: `SI_USER` and `SI_QUEUE` in the .ph files perl's h2ph writes (`wait.ph`, `signal.ph`)
libniji: The .ph files define every constant of an enumeration without a name with the value a C program sees from the same header (header_checks/h2ph.py compares them): `SI_USER` is 0 and `SI_QUEUE` is -1, as in C and in the kernel's `si_code`.
glibc: The .ph files from its headers give `SI_USER` -3 and `SI_QUEUE` -4, while a C program sees 0 and -1 (black-box value dump of h2ph's output and a C probe, HEADERS-H2PH-CONSTANTS).
decision: D-X.223 (no compat option: the other values are not what the C library, a C program or the kernel uses for `si_code`; a Perl program comparing `si_code` with them would be wrong)
clauses: `no clause ID` (no spec clause covers h2ph; `spec/tools/header_checks/h2ph.py` values)
