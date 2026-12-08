---
order: 30
---
area: `abort` reached again in one process (from a `SIGABRT` handler, or after a handler left by `longjmp`)
libniji: Ends the process by `SIGABRT` at once; only the first `abort` runs a handler (D-1.15), as glibc 2.41 does for a handler that calls `abort` again. Gain: libsodium's `CATCHABLE_ABRT` configure probe answers as on a current distribution (Debian trixie). No compatibility option: the behaviour is the later release's, which programs built on a current distribution already meet, and no package of the configure corpus (CONFIGURE-DIFF, 438 packages) depends on the 2.39 answer.
glibc: Each `abort` runs the installed handler again (libsodium's probe: its third handler exits with status 0).
decision: D-1.15; ruling #8813
clauses: `s1_2_c_4_1_again`
