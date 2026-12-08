---
order: 50
---
area: `uc_flags` of a user context with the shadow stack on
libniji: `getcontext`, `swapcontext` and `makecontext` set it to 0 on a thread with a shadow stack (opt-in, D-21.6), so that `setcontext` can tell their contexts from the kernel's signal frames (`UC_SIGCONTEXT_SS`) and resume either on the right shadow-stack entry. Without a shadow stack they leave it unchanged. No compatibility option: the field has no meaning for a user context, and stale bits in it would make `setcontext` treat a user context as a signal frame.
glibc: All three leave `uc_flags` unchanged.
decision: D-21.7
clauses: `s21_1_g_0`
