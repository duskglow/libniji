---
order: 3060
---
area: `bsd_signal` declaration (`<signal.h>`; slice 8; ruling #6378)
libniji: Not declared by any libniji header (POSIX removed the interface in 2008); the symbol stays exported with its version, so existing binaries resolve it. Compatibility option COMPAT-33, not implemented.
glibc: Declared where the BSD signal interface is visible.
decision: D-X.117 (extends D-X.113)
clauses: no clause ID (header content)
