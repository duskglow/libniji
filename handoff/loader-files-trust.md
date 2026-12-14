# LOADER-FILES-TRUST (TF-3), branch task/loader-files-trust, WIP leg 1 (NOT built, NOT tested)

Done (uncompiled edits; script /home/claude/w/.scratch/LOADER-FILES-TRUST/edit1.py, already applied):
- niji_trust Reason::Malformed (+name). state.rs: TRUST facts (keep_trust/keep_loader_path/keep_program_name/trust_facts).
- trusted.rs: open_trusted(kind,path,secure,real_uid,loader_owner:Fn,unmapped:FnOnce): empty file = Absent (never reported); second verdict with
  niji::time::unmapped_owner on an Owner refusal (not secure); system_file(kind,path) -> Option<(view,Identity)> reports Ignored; malformed();
  loader_owner() (PT_INTERP path or /proc/self/exe; None if owner is the unmapped overflow uid); LD_DEBUG=trust via envp.
- image.rs read_cache and entry.rs preload read go through system_file; entry.rs keep_trust(secure, AT_UID==AT_EUID, envp).

Next steps:
1. Sync to shiki:~/w/sh3, cargo check; fix errors (AT_UID/AT_EUID import added by sed on entry.rs line 9; the `path_addr as *const c_void` cast in loader_owner needs the repo's conv idiom; clippy).
2. entry.rs run(): before the preload read call state::keep_program_name(path, else argv[0]) and keep_loader_path(bias+p_vaddr of PT_INTERP, type 3) only when kernel-started (path==0); else 0.
3. Remove the trust-open ROWS for entry.rs/image.rs in xtask/src/trust_open.rs (open_whole stays for trace.rs etc.).
4. Tests: rule-5 cache corpus (0666, FIFO, directory, user-owned under secure -> default dirs + one record), preload 0666 -> nothing preloaded + one record, unshare -r (C12), Malformed. Plants via cargo xtask plants (handoff/LOADER-FILES-TRUST-plants.txt).
5. Measure start-up rows before/after vs origin/next products (+720 kernel/start expected) and dlopen rows (K5; anything beyond R2 = RULING NEEDED).
6. D-X.254 extension record (Malformed, M2, G3).

Informational: loader_owner is None when the owner is the unmapped overflow uid (exact K1 would also exclude a mapped 65534; minor). No jobs run yet.
