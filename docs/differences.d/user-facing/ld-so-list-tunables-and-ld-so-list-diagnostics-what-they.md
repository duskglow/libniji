---
order: 100
---
area: `ld.so --list-tunables` and `ld.so --list-diagnostics`: what they list (§27, ld.so(8); LDSO-PROGRAM-OPTIONS-REST-2 probe)
libniji: The same line forms and exit status 0. `--list-tunables` lists libniji's own tunables (`niji.*`, docs/tunables.md), sorted by name, with their values from `GLIBC_TUNABLES` or the default. `--list-diagnostics` gives `dl_hwcaps_subdirs`, `dl_pagesize`, `dl_platform`, the `dso.*`, `env`/`env_filtered`, `path.rtld`, `path.system_dirs`, `version.libniji`, `version.version` and `auxv` keys (`a_type`, `a_val`); a non-printing byte in a quoted value is a three-digit octal escape of its value (a tab is `\011`, byte 0xe9 `\351`). No compatibility option: the lists describe the running library, so the reference's names, values and keys would describe tunables and state libniji does not have
glibc: The reference's 41 `glibc.*` tunables; its diagnostics (75 key names against libniji's 11, indexes aside) add kernel (`uname.*`) and x86 CPU (`x86.cpu_features.*`) keys, `dl_hwcap`..`dl_hwcap4`, `dl_hwcap_important`, `dl_hwcaps_subdirs_active`, `dl_dst_lib`, `dl_profile_output`, `dl_string_platform`, `path.prefix`, `path.sysconfdir`, `version.release` and `auxv.a_val_string`, and have no `version.libniji`; the same bytes print as `\001` (tab) and `\771` (0xe9) (black-box probe)
decision: D-27.88
clauses: `no clause ID` (`crates/ld/tests/ldso_program_options.rs`)
