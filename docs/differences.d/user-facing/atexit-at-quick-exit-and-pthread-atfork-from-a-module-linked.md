---
order: 160
---
area: `atexit`, `at_quick_exit` and `pthread_atfork` from a module linked through the opt-in link-stub directory `niji-owner/` (§1.2, §27; a libniji extension, opt-in; probes P1-P3 of handoff/DL-NONSHARED-OPTOUT.md)
libniji: `libc.so.6` exports the three at the libniji-only node `NIJI_OWNER_1` as non-default versions, so only an opted-in link binds them; such a module needs no `libc_nonshared.a`. Its registrations are attributed to the calling module at registration, run (exit) or are forgotten (quick exit, fork) when that module is unloaded, and also when the module holding the handler is unloaded, never after the code is unmapped. Gain: handlers registered through the library itself are tied to their module without a link-time archive. The default link is unchanged (the archive's stubs, owner-only unload, two-way compatible); restoring the reference's behaviour is linking without `niji-owner/` (compat option COMPAT-30, `records/compat/COMPAT-30.toml`). An opted-in program is refused by a loader without the node, which names it
glibc: No such version node; the three are reached through the link-time archive's stubs
decision: D-27.29; rulings #4860-#4862
clauses: `s1_2_c_5`
