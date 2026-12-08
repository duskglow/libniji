---
order: 90
---
area: `ld.so` run as a program: `--audit` (§27, ld.so(8); LDSO-RUN-PROGRAM probe)
libniji: Not implemented, never silently ignored: libniji's loader has no rtld-audit interface, so each object in LIST gets `ERROR: ld.so: object '<name>' cannot be loaded as audit interface: libniji's loader has no audit interface; ignored.` and the program runs without it. Every other ld.so(8) option is implemented as the reference has it (D-27.88). No compatibility option: the reference's behaviour comes back by implementing rtld-audit (a separate phase, ruling #7514), not with a switch
glibc: The auditor's `la_version` is called (black-box probe)
decision: D-27.80
clauses: `no clause ID` (`crates/ld/tests/ldso_program_options.rs`)
