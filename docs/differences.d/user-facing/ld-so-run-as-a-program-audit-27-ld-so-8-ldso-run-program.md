---
order: 90
---
area: `ld.so` rtld-audit: `LD_AUDIT`, `DT_AUDIT`, `DT_DEPAUDIT`, `--audit` (§27.2, rtld-audit(7))
libniji: Core rtld-audit interface implemented (`la_version`, `la_activity`, `la_objsearch`, `la_objopen`, `la_preinit`, `la_symbind64`, `la_objclose`, isolated audit link-map namespaces, `AT_SECURE` filtering). PLT entry/exit interception (`la_x86_64_gnu_pltenter`, `la_x86_64_gnu_pltexit`) is not yet wired into the lazy PLT trampoline; symbol redirection via `la_symbind64` and `LA_SYMB_NOPLTENTER`/`LA_SYMB_NOPLTEXIT` flag handling work across eager, lazy, and `dlsym` bindings.
glibc: Implements both core rtld-audit and architecture PLT entry/exit callbacks (`la_x86_64_gnu_pltenter`, `la_x86_64_gnu_pltexit`)
decision: D-27.80
clauses: `s27_2_c_0` (`crates/ld/tests/ld_audit.rs`, `crates/ld/tests/ldso_program_options.rs`)
