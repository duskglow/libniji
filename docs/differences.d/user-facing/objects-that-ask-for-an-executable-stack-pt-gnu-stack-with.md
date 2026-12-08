---
order: 50
---
area: Objects that ask for an executable stack (`PT_GNU_STACK` with `PF_X`, as `-z execstack` links, and as GCC marks an object whose nested functions are taken by address; §27 dynamic loader, phase 14)
libniji: Refused by default: `dlopen` fails with a `dlerror` message naming the object and its caller and maps nothing, and a program or startup dependency that asks for one is refused at startup with a diagnostic naming it and the program; no stack is made executable. Each refusal names the ways in, both allowlist directories included. Gain: security (one library cannot make every thread stack of the process executable). Flag: COMPAT-19, implemented: `GLIBC_TUNABLES=niji.compat.execstack=1` accepts such objects and makes the stacks executable as the reference does (ignored in a secure process, as COMPAT-12; D-27.66); so does listing an object's resolved path in a root-owned fragment, `/etc/niji/execstack.d/*.conf` (administrator) or `/usr/lib/niji/execstack.d/*.conf` (vendor), one exact path per line, also ignored in a secure process (D-27.102)
glibc: The object is loaded; after the `dlopen` the main stack and the stacks of threads created before it are mapped `rwxp`, and a program linked that way starts with `rwxp` stacks (black-box probe, DL-THREAT-TEXT)
decision: threat model loader rule 10; R14-13; owner approval R14-15 (#2549, 2026-11-04)
clauses: `no clause ID` (§27 has no clause for `PT_GNU_STACK` yet; DL-29 rule 10 test; `crates/ld/tests/exec_stack.rs`)
