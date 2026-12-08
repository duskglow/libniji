---
order: 2800
---
area: `__libc_freeres`
libniji: Now follows glibc (D-29.7, replacing ruling #1317's inert design): releases the buffers libniji allocated for streams (pending output written first; a stream with input read ahead keeps its buffer) and the calling thread's getpw*/netdb results, resolver state and `dlerror` record. Each part allocates again on its next use, so a second call finds nothing to release and a call mid-run loses no stream data; a getpw*/netdb result the calling thread obtained before the call is no longer valid after it.
glibc: Releases its internal allocations, for leak checkers to call at exit.
decision: D-29.7; compat flag COMPAT-11 withdrawn (nothing to restore)
clauses: `s29_4_c_1`, `s29_4_c_1_counted`
