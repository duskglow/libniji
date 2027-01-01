# Code map (generated: `cargo xtask codemap`; do not edit by hand above the hand-written sections)

Where each spec section lives. Exported symbols: `grep -P '^strlen\t' docs/codemap/symbols.tsv`
(symbol, version, defining file:line, first implementation call). Plan index: implementation-plan.md.
Differential (`*_products.rs`) tests are listed once at the end; `cargo xtask affected --list` shows
exactly which tests a change reaches.

| § | Title | Boundary (C entry points) | Library modules used | Clause tests | Conformance | Decisions | Behaviour records |
|---|---|---|---|---|---|---|---|
| 1 | Program startup, termination and the program environment | crates/boundary/src/posix/s01_startup.rs | abi::ctypes, boundary::argp, boundary::conv, boundary::heap, boundary::options, boundary::owner, boundary::process, boundary::ret, boundary::runtime, boundary::strz, boundary::thread, legacy::exit_handlers, legacy::stubs | s01_startup_symbols.rs, crates/core/tests/s01_startup_clauses.rs | s01_abort.c, s01_argp.c, s01_cxa_finalize.c, s01_env.c, s01_envfind.c, s01_envscan.c, s01_exit_order.c, s01_exit_status.c, s01_exit_threads.c, s01_ifunc.c, s01_irelative_relro.c, s01_quick_exit.c, s01_relro.c, s01_secure.c, s01_startup.c, s01_static_pie.c, s01_static_pie_multi_writable.c, s01_static_pie_rela.c, s01_streams.c, s01_symbols_options.c, s01_thread_dtors.c, s01_tunables.c | plan/07-decisions/s01-program-startup-termination-and-environment.md | aio.md, argp.md, backtrace.md, catalogs.md, dns.md, env-cache.md, fstree.md, getopt.md, mallocdbg.md, mntent.md, netaddr.md, netdb.md, noproc.md, patterns.md, posixipc.md, process.md, specman.md, syslog.md, terminals.md, timefmt.md, timers.md, users.md, zones.md |
| 2 | Error reporting and diagnostics | crates/boundary/src/posix/s02_diagnostics.rs | abi::ctypes, boundary::backtrace, boundary::conv, boundary::fmtmsg, boundary::process, boundary::report, boundary::ret, boundary::strz, boundary::tb, boundary::thread | s02_diagnostics_symbols.rs, crates/core/tests/s02_diagnostics_clauses.rs | s02_assert.c, s02_assert_perror.c, s02_backtrace.c, s02_backtrace_static_pie.c, s02_chk_fail.c, s02_error_returns.c, s02_report.c, s02_stack_smash.c | plan/07-decisions/s02-error-reporting-and-diagnostics.md | backtrace.md, compat-objects.md, diagnostics.md, fmtmsg.md |
| 3 | Memory allocation | crates/boundary/src/posix/s03_memory.rs | abi::ctypes, abi::layout, boundary::caller_alloc, boundary::conv, boundary::data, boundary::dlerr, boundary::heap, boundary::raw, boundary::resolv, boundary::ret, boundary::stdio, boundary::users, legacy::malloc_compat, legacy::obstack | s03_memory_symbols.rs, crates/core/tests/s03_memory_clauses.rs | s03_fast_paths.c, s03_keep_empty_tunable.c, s03_mcheck.c, s03_mcheck_default.c, s03_mcheck_pedantic.c, s03_mtrace.c, s03_mtrace_secure.c, s03_perturb.c, s03_perturb_tunable.c, s03_rlimit_as.c, s03_rlimit_as_raised.c | plan/07-decisions/s03-memory-allocation.md | compat-objects.md, ctype-objects.md, mallocdbg.md |
| 4 | Byte arrays and strings | crates/boundary/src/posix/s04_strings.rs | abi::ctypes, boundary::caller_alloc, boundary::conv, boundary::dispatch, boundary::errno, boundary::ffi, boundary::hot, boundary::locale, boundary::native, boundary::ret, boundary::strz, boundary::sys, kernel::errno, legacy::cstring, legacy::string_compat | s04_strings_symbols.rs, crates/core/tests/s04_strings_clauses.rs | s04_casecmp_locales.c, s04_classed_memset.c, s04_strings_early_copies.c, s04_strings_smoke.c | plan/07-decisions/s04-byte-arrays-and-strings.md |  |
| 5 | Character classification and case mapping | crates/boundary/src/posix/s05_ctype.rs | abi::ctypes, boundary::conv, boundary::locale, boundary::ret, boundary::strz, legacy::ctype_tables | s05_ctype_symbols.rs, crates/core/tests/s05_ctype_clauses.rs | s05_ctype_legacy_objects.c, s05_ctype_legacy_objects_got.c, s05_ctype_words.c | plan/07-decisions/s05-character-classification.md | ctype-objects.md, ctype-words.md |
| 6 | Multibyte text, wide characters and character-set conversion | crates/boundary/src/posix/s06_multibyte.rs | abi::ctypes, boundary::conv, boundary::heap, boundary::iconv, boundary::locale, boundary::ret, boundary::strz, legacy::mb_compat, legacy::mb_state | s06_multibyte_symbols.rs, crates/core/tests/s06_multibyte_clauses.rs | s06_mbrtowc_quick_ceiling.c | plan/07-decisions/s06-multibyte-text-wide-characters-and.md |  |
| 7 | Locales and message translation | crates/boundary/src/posix/s07_locale.rs | abi::ctypes, abi::layout, boundary::catalog, boundary::conv, boundary::heap, boundary::locale, boundary::monetary, boundary::regex, boundary::ret, boundary::strz | s07_locale_symbols.rs, crates/core/tests/s07_locale_clauses.rs | s07_langinfo_items.c, s07_newlocale_cxx.c, s07_setlocale_first_case.c, s07_strfmon.c, s07_symbols_strfmon.c | plan/07-decisions/s07-locales-and-message-translation.md | catalogs-format.md, catalogs.md, ctype-words.md, env-cache.md, strfmon.md |
| 8 | Numeric conversion and integer arithmetic | crates/boundary/src/posix/s08_numeric.rs | abi::ctypes, abi::layout, abi::pack, boundary::conv, boundary::locale, boundary::ret, boundary::strz, boundary::sys, boundary::users, kernel::machine, legacy::num_compat, legacy::string_compat | s08_numeric_symbols.rs, crates/core/tests/s08_numeric_clauses.rs | s08_strto_fenv_flags.c, s08_strto_internal_group.c | plan/07-decisions/s08-numeric-conversion-and-integer-arithmetic.md | zones.md |
| 9 | Random numbers | crates/boundary/src/posix/s09_random.rs | abi::ctypes, abi::layout, boundary::cancel, boundary::conv, boundary::ret, boundary::sys, kernel::sys, legacy::prng_global, legacy::prng_r | s09_random_symbols.rs, crates/core/tests/s09_random_clauses.rs |  | plan/07-decisions/s09-random-numbers.md |  |
| 10 | Mathematics (`libm`) | crates/boundary/src/posix/s10_math.rs, crates/boundary/src/posix/s10_math_gen.rs | abi::ctypes, abi::layout, boundary::conv, boundary::hot, boundary::mathret, boundary::ret, boundary::strz, boundary::sys, rt::fpu | s10_math_symbols.rs, crates/math/tests/s10_math_clauses.rs | s10_sqrt_env.c, s10_sqrtl_entry.c | plan/07-decisions/s10-mathematics.md | libm-complex.md, libm-elem-ld.md, libm-elem.md, libm-exact.md, libm-special-ld.md, libm-special.md, math-ftz-daz.md |
| 11 | Low-level I/O on file descriptors | crates/boundary/src/posix/s11_lowio.rs | abi::ctypes, abi::layout, boundary::aio, boundary::cancel, boundary::conv, boundary::heap, boundary::raw, boundary::ret, boundary::strz, boundary::sys, kernel::errno, kernel::fd, kernel::mem, kernel::sys, kernel::uapi, legacy::io_compat | s11_lowio_symbols.rs, crates/core/tests/s11_lowio_clauses.rs | s11_aio_listio.c, s11_private_descriptors.c, s11_variadic.c | plan/07-decisions/s11-low-level-i-o.md | aio.md, noproc.md |
| 12 | Buffered streams (`<stdio.h>`) | crates/boundary/src/posix/s12_stdio.rs | abi::ctypes, abi::layout, boundary::conv, boundary::heap, boundary::printf, boundary::ret, boundary::scanf, boundary::stdio, boundary::strz, boundary::users, legacy::printf_registry, legacy::stdio_compat | s12_stdio_symbols.rs, crates/core/tests/s12_stdio_clauses.rs | s12_fortify_printf_dso.c, s12_ftell_alone.c, s12_malloc_fails.c, s12_printf.c, s12_registry.c, s12_scanf.c, s12_stdio_front.c, s12_stdio_lockfile.c, s12_stdio_mt_front.c, s12_stdio_window.c, s12_symbols_libio.c, s12_symbols_printf.c, s12_symbols_printf_chk.c, s12_symbols_registry.c, s12_symbols_scanf.c, s12_wide_byte_reads.c | plan/07-decisions/s12-buffered-streams.md | compat-libio.md, getline-info.md, printf-registry.md, scanf.md, tempnam.md, terminals.md |
| 13 | File-system interface | crates/boundary/src/posix/s13_filesystem.rs | abi::callback, abi::ctypes, abi::layout, boundary::conv, boundary::dirtree, boundary::errno, boundary::ffi, boundary::heap, boundary::locale, boundary::mntent, boundary::raw, boundary::ret, boundary::strz, boundary::sys, kernel::errno, kernel::fd, kernel::path, kernel::sys, kernel::uapi, legacy::fs_compat, legacy::fs_tree, legacy::stubs, legacy::versioned | s13_filesystem_symbols.rs, crates/core/tests/s13_filesystem_clauses.rs | s13_arpa_ftp_names.c, s13_efault.c, s13_readdir_alone.c | plan/07-decisions/s13-file-system.md | efault.md, fstree.md, mntent.md, noproc.md |
| 14 | Searching, sorting and pattern matching | crates/boundary/src/posix/s14_search.rs | abi::callback, abi::ctypes, abi::layout, boundary::conv, boundary::patterns, boundary::regex, boundary::ret, boundary::strz, legacy::search_c | s14_search_symbols.rs, crates/core/tests/s14_search_clauses.rs | s14_glob_dir.c, s14_regexec_min_stack.c | plan/07-decisions/s14-searching-sorting-and-patterns.md | env-cache.md, patterns.md, regex-nesting-depth.md, regex-pre14-triage.md, regex-submatch-analysis.md |
| 15 | Sockets and network interfaces | crates/boundary/src/posix/s15_sockets.rs | abi::ctypes, boundary::cancel, boundary::conv, boundary::errno, boundary::netaddr, boundary::raw, boundary::ret, boundary::strz, boundary::sys, kernel::mem, kernel::strpool, kernel::sys, kernel::uapi, legacy::inet_compat, legacy::net_compat | s15_sockets_symbols.rs, crates/core/tests/s15_sockets_clauses.rs | s15_accept_seccomp.c | plan/07-decisions/s15-sockets-and-network-interfaces.md | netaddr.md, netdb.md |
| 16 | Name services and databases | crates/boundary/src/posix/s16_nameservices.rs | abi::ctypes, abi::layout, boundary::caller_alloc, boundary::conv, boundary::gai_async, boundary::netaddr, boundary::netdb, boundary::resolv, boundary::ret, boundary::strz, boundary::users, kernel::errno, kernel::uapi | s16_nameservices_symbols.rs, crates/core/tests/s16_nameservices_clauses.rs |  | plan/07-decisions/s16-name-services.md | dns.md, netdb.md, ns-gaps.md |
| 17 | Users, groups, credentials and login accounting | crates/boundary/src/posix/s17_users.rs | abi::ctypes, abi::layout, boundary::conv, boundary::nr, boundary::raw, boundary::ret, boundary::setxid, boundary::strz, boundary::sys, boundary::users, kernel::sys, legacy::cred_compat, legacy::nss_files | s17_users_symbols.rs, crates/core/tests/s17_users_clauses.rs | s17_initgroups.c, s17_setxid.c, s17_setxid_abort.c, s17_setxid_ids.c, s17_setxid_race.c | plan/07-decisions/s17-users-groups-and-credentials.md | noproc.md, users.md |
| 18 | Processes | crates/boundary/src/posix/s18_processes.rs | abi::ctypes, abi::layout, boundary::cancel, boundary::conv, boundary::ffi, boundary::fork, boundary::heap, boundary::nscache, boundary::pthread, boundary::raw, boundary::ret, boundary::spawn, boundary::strz, boundary::sys, kernel::errno, kernel::fd, kernel::sys, kernel::uapi, legacy::spawn_compat | s18_processes_symbols.rs, crates/core/tests/s18_processes_clauses.rs | s18_exec.c, s18_fork.c, s18_fork_aliases.c, s18_fork_reset.c, s18_spawn_vm.c, s18_system_cancel.c, s18_vfork.c | plan/07-decisions/s18-processes.md | noproc.md, process.md |
| 19 | Terminals, job control and pseudo-terminals | crates/boundary/src/posix/s19_terminals.rs | abi::ctypes, abi::layout, abi::pack, boundary::cancel, boundary::conv, boundary::ret, boundary::strz, boundary::sys, boundary::terminal, kernel::uapi, legacy::stubs, legacy::term_compat | s19_terminals_symbols.rs, crates/core/tests/s19_terminals_clauses.rs | s19_terminals.c | plan/07-decisions/s19-terminals.md | noproc.md, terminals.md |
| 20 | Signals | crates/boundary/src/posix/s20_signals.rs | abi::ctypes, abi::layout, boundary::cancel, boundary::conv, boundary::errno, boundary::raw, boundary::report, boundary::ret, boundary::strz, boundary::sys, boundary::thread, kernel::errno, kernel::sys, kernel::uapi, legacy::signal_compat, rt::thread | s20_signals_symbols.rs, crates/core/tests/s20_signals_clauses.rs | s20_internal_signal.c, s20_psignal_stream.c, s20_pthread_kill.c, s20_sigstksz_dynamic.c | plan/07-decisions/s20-signals.md | compat-objects.md |
| 21 | Non-local control transfer and execution contexts | crates/boundary/src/posix/s21_contexts.rs | abi::ctypes, abi::layout, boundary::context, boundary::conv | s21_contexts_symbols.rs, crates/core/tests/s21_contexts_clauses.rs | s21_context.c, s21_context_fpu.c, s21_longjmp_chk.c, s21_setjmp.c, s21_shadow_stack.c, s21_shstk_optin.c, s21_shstk_optin_static.c | plan/07-decisions/s21-contexts.md | setjmp.md |
| 22 | Threads and synchronization | crates/boundary/src/posix/s22_threads.rs | abi::ctypes, abi::layout, boundary::cancel, boundary::conv, boundary::ffi, boundary::fork, boundary::heap, boundary::pthread, boundary::ret, boundary::strz, boundary::sync, kernel::uapi | s22_threads_symbols.rs, crates/core/tests/s22_threads_clauses.rs | s22_cancel.c, s22_cancel_fast.c, s22_cancel_points.c, s22_cancel_race.c, s22_compat_condvar.c, s22_default_attr_race.c, s22_errno.c, s22_getattr_affinity.c, s22_getattr_affinity_dyn.c, s22_key_nomem.c, s22_last_exit.c, s22_lifecycle.c, s22_more.c, s22_mutex_alone.c, s22_mutex_clone.c, s22_once_cxx.c, s22_once_unwind.c, s22_order.c, s22_past_deadline.c, s22_rwlock_self.c, s22_sched_record.c, s22_sched_record_dyn.c, s22_sem_named_many.c, s22_stack_bounds.c, s22_stack_bounds_a128.c, s22_stack_bounds_dyn.c, s22_stack_sandbox.c, s22_symbols.c, s22_sync.c, s22_tid_offset.c | plan/07-decisions/s22-threads.md | key-nomem.md, noproc.md |
| 23 | Time, clocks and timers | crates/boundary/src/posix/s23_time.rs | abi::ctypes, abi::layout, boundary::cancel, boundary::conv, boundary::heap, boundary::locale, boundary::raw, boundary::ret, boundary::strz, boundary::sys, boundary::timefmt, boundary::timer, boundary::zone, kernel::errno, kernel::sys, kernel::uapi, legacy::clock_compat, legacy::getdate, legacy::time_compat | s23_time_symbols.rs, crates/core/tests/s23_time_clauses.rs, crates/core/tests/s23_strptime_engine.rs | s23_timefmt.c, s23_tz_secure.c, s23_tzfresh.c, s23_zones.c | plan/07-decisions/s23-time.md | env-cache.md, time-gaps.md, timefmt.md, timers.md, zones.md |
| 24 | Resource limits, scheduling and system information | crates/boundary/src/posix/s24_system.rs | abi::ctypes, boundary::conv, boundary::ffi, boundary::heap, boundary::netaddr, boundary::nr, boundary::process, boundary::raw, boundary::ret, boundary::strz, boundary::sys, kernel::errno, kernel::sys, kernel::uapi, legacy::sys_compat, legacy::sysconf_table | s24_system_symbols.rs, crates/core/tests/s24_system_clauses.rs | s24_hostname_chk.c, s24_variadic.c | plan/07-decisions/s24-resources-and-system-information.md | compat.md, noproc.md |
| 25 | Inter-process communication | crates/boundary/src/posix/s25_ipc.rs | abi::ctypes, boundary::cancel, boundary::conv, boundary::heap, boundary::mqueue, boundary::raw, boundary::ret, boundary::strz, boundary::sys, boundary::timer, kernel::sys, kernel::uapi, legacy::ipc_compat | s25_ipc_symbols.rs, crates/core/tests/s25_ipc_clauses.rs | s25_mqueue.c, s25_semctl.c | plan/07-decisions/s25-ipc.md | posixipc.md |
| 26 | System logging | crates/boundary/src/posix/s26_syslog.rs | abi::ctypes, boundary::conv, boundary::strz, boundary::syslog, legacy::log_compat | s26_syslog_symbols.rs, crates/core/tests/s26_syslog_clauses.rs |  | plan/07-decisions/s26-29.md | syslog.md |
| 27 | Dynamic linking and loading | crates/boundary/src/posix/s27_dynlink.rs | abi::ctypes, abi::layout, boundary::conv, boundary::dlerr, boundary::ffi, boundary::fork, boundary::ld, boundary::process, boundary::strz, boundary::sys, boundary::tb, kernel::auxv, kernel::uapi, rt::cpu | s27_dynlink_symbols.rs, crates/core/tests/s27_dynlink_clauses.rs | s27_cpuid_feature_leaf.c, s27_dl_find_object.c, s27_dl_iterate_phdr.c, s27_dladdr.c, s27_dlerror_threads.c, s27_dlinfo.c, s27_dlopen_failures.c, s27_dlopen_tls_dynamic.c, s27_dlopen_tls_surplus.c, s27_dlsym_handles.c, s27_dynamic_address_entries.c, s27_dynlink_helper_dlsym.c, s27_static_pie_load_offset.c |  | dynlink-preload.md, dynlink-secure.md, dynlink.md |
| 28 | Profiling and instrumentation | crates/boundary/src/posix/s28_profiling.rs | abi::ctypes, boundary::conv, boundary::ffi, boundary::fork, boundary::process, boundary::raw, boundary::ret, boundary::strz, boundary::sys, kernel::errno, kernel::fd, kernel::sys, kernel::uapi, legacy::signal_compat, rt::futex | s28_profiling_symbols.rs, crates/core/tests/s28_profiling_clauses.rs |  |  |  |
| 29 | Legacy and compatibility subsystems | crates/boundary/src/posix/s29_legacy.rs, crates/boundary/src/posix/s29_rpc_auth.rs, crates/boundary/src/posix/s29_rpc_clnt.rs, crates/boundary/src/posix/s29_rpc_svc.rs, crates/boundary/src/posix/s29_xdr_streams.rs | abi::ctypes, abi::layout, boundary::errno, boundary::heap, boundary::report, boundary::ret, boundary::rpc_text, boundary::sys, boundary::users, kernel::sys, kernel::uapi, legacy::stubs, legacy::sunrpc, legacy::sunrpc_rec, rt::cap | s29_legacy_symbols.rs, crates/core/tests/s29_legacy_clauses.rs, s29_rpc_auth_stubs.rs, s29_rpc_clnt_svc_stubs.rs |  |  | compat-objects.md, compat.md, regexp-h.md |
| 30 | Catalogue of historical accidents and path dependencies |  |  |  |  |  |  |
| 31 | Utilities |  |  | crates/core/tests/s31_utilities_clauses.rs |  | plan/07-decisions/s31-utilities.md |  |

Differential tests (`*_products.rs`: `crates/*/tests/` and the area binaries' modules, `crates/products/tests/<area>/`): crates/products/tests/image/cold_bss_products.rs, crates/products/tests/image/heap_meta_products.rs, crates/products/tests/image/hot_text_products.rs, crates/products/tests/image/iconv_reloc_products.rs, crates/products/tests/image/mallocdbg_products.rs, crates/products/tests/image/sandbox_products.rs, crates/products/tests/image/tool_symtab_products.rs, crates/products/tests/math/complex_f128_products.rs, crates/products/tests/math/complex_ld_cr_products.rs, crates/products/tests/math/complex_ld_products.rs, crates/products/tests/math/complex_products.rs, crates/products/tests/math/elem_f128_products.rs, crates/products/tests/math/elem_ld_products.rs, crates/products/tests/math/elem_products.rs, crates/products/tests/math/exact_products.rs, crates/products/tests/math/special_f128_products.rs, crates/products/tests/math/special_ld_products.rs, crates/products/tests/math/special_products.rs, crates/products/tests/math/x87_nan_products.rs, crates/products/tests/runtime/aio_products.rs, crates/products/tests/runtime/backtrace_products.rs, crates/products/tests/runtime/bincompat_corpus_products.rs, crates/products/tests/runtime/crt_products.rs, crates/products/tests/runtime/cxx_throw_products.rs, crates/products/tests/runtime/deb_symbols_products.rs, crates/products/tests/runtime/digits_dots_products.rs, crates/products/tests/runtime/failinject_products.rs, crates/products/tests/runtime/forced_unwind_products.rs, crates/products/tests/runtime/gai_down_products.rs, crates/products/tests/runtime/gai_queue_products.rs, crates/products/tests/runtime/gmon_products.rs, crates/products/tests/runtime/hostconf_diag_products.rs, crates/products/tests/runtime/hostconf_env_products.rs, crates/products/tests/runtime/iconv_codespace_products.rs, crates/products/tests/runtime/legacy_default_products.rs, crates/products/tests/runtime/libmvec_products.rs, crates/products/tests/runtime/netaddr_products.rs, crates/products/tests/runtime/ns_parse_products.rs, crates/products/tests/runtime/sonames_products.rs, crates/products/tests/runtime/thread_db_products.rs, crates/products/tests/runtime/timers_products.rs, crates/products/tests/system/admin_products.rs, crates/products/tests/system/catalogs_products.rs, crates/products/tests/system/dns_products.rs, crates/products/tests/system/fstree_products.rs, crates/products/tests/system/mntent_products.rs, crates/products/tests/system/netdb_products.rs, crates/products/tests/system/noproc_products.rs, crates/products/tests/system/nscache_products.rs, crates/products/tests/system/patterns_products.rs, crates/products/tests/system/posixipc_products.rs, crates/products/tests/system/process_products.rs, crates/products/tests/system/syslog_products.rs, crates/products/tests/system/terminals_products.rs, crates/products/tests/system/users_products.rs, crates/products/tests/text/argp_products.rs, crates/products/tests/text/diag_products.rs, crates/products/tests/text/env_contract_products.rs, crates/products/tests/text/getopt_products.rs, crates/products/tests/text/iconv_charmaps_products.rs, crates/products/tests/text/iconv_listing_products.rs, crates/products/tests/text/iconv_products.rs, crates/products/tests/text/langpack_products.rs, crates/products/tests/text/locale_products.rs, crates/products/tests/text/monetary_products.rs, crates/products/tests/text/printf_corpus_products.rs, crates/products/tests/text/printf_products.rs, crates/products/tests/text/regex_corpus_products.rs, crates/products/tests/text/registry_products.rs, crates/products/tests/text/scanf_products.rs, crates/products/tests/text/stdio_products.rs, crates/products/tests/text/timefmt_products.rs, crates/products/tests/text/versions_products.rs, crates/products/tests/text/wstream_products.rs, crates/products/tests/text/zones_products.rs

Other crates: abi, boundary, charmaps, collate-root, core, kernel, ld, ld-so, ldconfig-bin, legacy, libc-so, libm-so, libresolv-so, locale, localedef-bin, math, mathtools, mem, native, products, rt, spectest, trust

## System files the library reads or writes

| Path | Named at (file:line; the first is usually the constant) |
|---|---|
| `/dev/` | crates/legacy/src/accounting.rs:475 |
| `/dev/console` | crates/boundary/src/fmtmsg.rs:306, crates/core/src/log.rs:66, crates/core/src/term.rs:505 |
| `/dev/log` | crates/core/src/log.rs:64 |
| `/dev/null` | crates/boundary/src/fork.rs:976, crates/boundary/src/fork.rs:977, crates/boundary/src/ld/trusted.rs:148, crates/boundary/src/selftest.rs:548, crates/boundary/src/spawn.rs:880, crates/boundary/src/spawn.rs:956, crates/rt/src/start.rs:266 |
| `/dev/ptmx` | crates/core/src/term.rs:334, crates/core/src/term.rs:506 |
| `/dev/pts/` | crates/core/src/term.rs:390, crates/core/src/term.rs:501 |
| `/dev/shm` | crates/core/src/trust_report.rs:43, crates/core/src/trust_report.rs:389 |
| `/dev/shm/` | crates/boundary/src/mqueue.rs:377, crates/boundary/src/nscache.rs:68 |
| `/dev/shm/niji-trust-1000` | crates/core/src/trust_report.rs:390 |
| `/dev/shm/sem.` | crates/boundary/src/sync.rs:978 |
| `/dev/shm/sem.niji-` | crates/boundary/src/sync.rs:1030 |
| `/dev/tty` | crates/boundary/src/stdio/wide.rs:317, crates/boundary/src/users.rs:980, crates/core/src/term.rs:502, crates/core/src/term.rs:504 |
| `/dev/ttyS` | crates/core/src/term.rs:503 |
| `/etc/.pwd.lock` | crates/legacy/src/accounting.rs:41 |
| `/etc/aliases` | crates/legacy/src/nss.rs:94 |
| `/etc/ethers` | crates/legacy/src/nss_files.rs:136 |
| `/etc/fstab` | crates/boundary/src/mntent.rs:41 |
| `/etc/gai.conf` | crates/legacy/src/nss.rs:86 |
| `/etc/group` | crates/legacy/src/nss_files.rs:45 |
| `/etc/gshadow` | crates/legacy/src/nss_files.rs:49 |
| `/etc/host.conf` | crates/legacy/src/nss.rs:85 |
| `/etc/hostid` | crates/legacy/src/sys_compat.rs:281 |
| `/etc/hosts` | crates/legacy/src/nss.rs:87 |
| `/etc/ld.so.cache` | crates/ld/src/ldconfig/mod.rs:192 |
| `/etc/ld.so.conf` | crates/ld/src/ldconfig/mod.rs:190 |
| `/etc/locale.conf` | crates/locale/src/cmds.rs:17 |
| `/etc/locale.gen` | crates/locale/src/cmds.rs:15 |
| `/etc/localtime` | crates/core/src/time.rs:46 |
| `/etc/netgroup` | crates/legacy/src/nss.rs:93 |
| `/etc/networks` | crates/legacy/src/nss.rs:88 |
| `/etc/niji/execstack.d` | crates/ld/src/exec_list.rs:14 |
| `/etc/nsswitch.conf` | crates/legacy/src/nss.rs:84 |
| `/etc/passwd` | crates/legacy/src/nss_files.rs:43 |
| `/etc/protocols` | crates/legacy/src/nss.rs:90 |
| `/etc/resolv.conf` | crates/legacy/src/resolv_compat.rs:51 |
| `/etc/rpc` | crates/legacy/src/nss.rs:91 |
| `/etc/services` | crates/legacy/src/nss.rs:89 |
| `/etc/shadow` | crates/legacy/src/nss_files.rs:47 |
| `/etc/shells` | crates/legacy/src/accounting.rs:43 |
| `/etc/ttys` | crates/legacy/src/accounting.rs:45 |
| `/etc/x` | crates/core/src/trust_report.rs:373 |
| `/proc/a` | crates/kernel/src/path.rs:22 |
| `/proc/ab` | crates/kernel/src/path.rs:15, crates/kernel/src/path.rs:15 |
| `/proc/loadavg` | crates/core/src/system.rs:190, crates/kernel/src/path.rs:10 |
| `/proc/self` | crates/boundary/src/ld/trusted.rs:125 |
| `/proc/self/auxv` | crates/boundary/src/sys/vdso.rs:77 |
| `/proc/self/environ` | crates/boundary/src/ld/exec_stack.rs:485, crates/core/src/trust_report.rs:280 |
| `/proc/self/exe` | crates/boundary/src/ld/exec_stack.rs:185, crates/boundary/src/ld/exec_stack.rs:185, crates/boundary/src/ld/link.rs:1134, crates/boundary/src/ld/trusted.rs:42 |
| `/proc/self/fd` | crates/core/src/process.rs:449, crates/legacy/src/io_compat.rs:39 |
| `/proc/self/fd/` | crates/boundary/src/ld/exec_stack.rs:512, crates/core/src/term.rs:461, crates/legacy/src/fs_compat.rs:66 |
| `/proc/self/fd/0123456789` | crates/legacy/src/accounting.rs:452 |
| `/proc/self/fdinfo/` | crates/boundary/src/spawn.rs:522 |
| `/proc/self/loginuid` | crates/legacy/src/accounting.rs:47 |
| `/proc/self/maps` | crates/boundary/src/ld/image.rs:2136, crates/boundary/src/ld/image.rs:2186, crates/boundary/src/ld/trusted.rs:163, crates/boundary/src/locale.rs:1507, crates/boundary/src/pthread.rs:328, crates/boundary/src/trusted.rs:233, crates/mathtools/src/check_cache.rs:192 |
| `/proc/self/mountinfo` | crates/core/src/system.rs:600 |
| `/proc/self/ns/user` | crates/legacy/src/nscache.rs:323 |
| `/proc/self/pagemap` | crates/boundary/src/classed.rs:133 |
| `/proc/self/stat` | crates/spectest/src/elapsed.rs:308 |
| `/proc/self/status` | crates/legacy/src/cred_compat.rs:54, crates/spectest/src/elapsed.rs:368 |
| `/proc/self/task` | crates/boundary/src/selftest.rs:47 |
| `/proc/self/task/` | crates/legacy/src/pthread_compat.rs:352 |
| `/proc/self/task/4321/comm` | crates/legacy/src/pthread_compat.rs:443 |
| `/proc/self/uid_map` | crates/core/src/time.rs:231 |
| `/proc/stat` | crates/core/src/system.rs:330 |
| `/proc/sys/kernel/ngroups_max` | crates/core/src/system.rs:500 |
| `/proc/sys/kernel/overflowuid` | crates/core/src/time.rs:209 |
| `/proc/sys/kernel/random/boot_id` | crates/legacy/src/nscache.rs:351 |
| `/proc/sys/vm/mmap_min_addr` | crates/boundary/src/dispatch.rs:339 |
| `/proc/thread-self` | crates/boundary/src/selftest.rs:44, crates/spectest/src/elapsed.rs:172 |
| `/proc/thread-self/status` | crates/core/src/system.rs:229 |
| `/sys/devices/system/cpu` | crates/core/src/system.rs:360 |
| `/sys/devices/system/cpu/online` | crates/core/src/system.rs:340 |
| `/usr/` | crates/core/src/catalog/xopen.rs:206 |
| `/usr/../lib/x` | crates/boundary/src/ld/exec_stack.rs:632 |
| `/usr/./lib/x` | crates/boundary/src/ld/exec_stack.rs:632 |
| `/usr/bin/ls` | crates/rt/src/start.rs:598 |
| `/usr/bin/prog` | crates/legacy/src/argp.rs:72 |
| `/usr/lib` | crates/ld/src/arch.rs:332, crates/ld/src/exec_list.rs:119 |
| `/usr/lib/` | crates/boundary/src/ld/exec_stack.rs:632 |
| `/usr/lib/libexample.so` | crates/boundary/src/ld/trusted.rs:190 |
| `/usr/lib/locale` | crates/core/src/locale/mod.rs:641, crates/locale/src/prog.rs:16 |
| `/usr/lib/locale/C.utf8/LC_CTYPE` | crates/core/src/locale/mod.rs:1093 |
| `/usr/lib/locale/locale-archive` | crates/core/src/locale/mod.rs:643, crates/locale/src/cmds.rs:21 |
| `/usr/lib/niji/execstack.d` | crates/ld/src/exec_list.rs:12 |
| `/usr/lib/x` | crates/boundary/src/ld/exec_stack.rs:635 |
| `/usr/lib/x.so` | crates/ld/src/exec_list.rs:119 |
| `/usr/lib/x86_64-linux-gnu` | crates/ld/src/arch.rs:332 |
| `/usr/share/i18n/SUPPORTED` | crates/locale/src/cmds.rs:19 |
| `/usr/share/i18n/charmaps` | crates/locale/src/prog.rs:12 |
| `/usr/share/i18n/charmaps/` | crates/legacy/src/global_locale.rs:143 |
| `/usr/share/i18n/locales` | crates/locale/src/prog.rs:14 |
| `/usr/share/locale` | crates/legacy/src/intl.rs:61 |
| `/usr/share/locale-langpack` | crates/legacy/src/intl.rs:65 |
| `/usr/share/locale/locale.alias` | crates/core/src/locale/mod.rs:645 |
| `/usr/share/zoneinfo` | crates/core/src/time.rs:48 |
| `/var/log/wtmp` | crates/legacy/src/accounting.rs:39 |
| `/var/run/utmp` | crates/legacy/src/accounting.rs:37 |

## Shared helpers (errno save/restore, reading files, ...)

* crates/boundary/src/errno.rs: `set` :17, `get` :24, `set_raw` :33
* crates/core/src/system.rs: `read_file` :98, `find_line` :118, `hostname` :172, `domainname` :180, `loadavg` :188, `seccomp_mode` :228, `new` :259, `feed` :266, `count_cpu_list` :303, `nprocs` :339, `nprocs_conf` :358, `pages` :395, `min_sigstksz` :406, `sigstksz` :427, `cache` :477, `sysconf` :486, `link_max` :560, `filesize_bits` :579, `has_symlinks` :589
* crates/kernel/src/errno.rs: `name` :49, `name_c` :54, `name_addr` :59

## Moving an export into assembly (checklist, COPY-FILL 2026-10-10)

1. Define the C name as a second label on the csys kernel under `#ifdef NIJI_EXPORT` (`csys/src/machine/fold.S` shows
   it); no `.macro`; `.p2align 6` per entry (D-4.22 MEM-K5b).
2. Keep the Rust function as an `export! { asm ... }` test twin (never `no_mangle`) so the boundary tests still reach the
   assembly; paths the assembly leaves go to an `export! { local ... }` function (hidden C name, tail-jumped to).
3. unsafe-audit: `unsafe` for the export machinery is allowed only in `crates/boundary/src/export.rs`; every block needs
   `// UNSAFE(<category>) SAFETY:` with the category the audit allows for that file.
4. xtask/src/copies.rs: a member that DEFINES memcpy/memmove/memset must also define the `niji_internal_*` entry unless
   it never uses the name (the asm object); check `cargo xtask so` still passes.
5. Symbol versions: `nm -D --defined-only target/niji/libc.so.6` shows the name with its GLIBC_x version and no new
   `niji_` global outside NIJI_NATIVE_1.
6. `cargo xtask opaque-audit` (tests calling exported names go through selftest::opaque), then `cargo xtask static` and
   `cargo xtask clippy` before vm_affected.
7. Data the asm reads and Rust writes: declare it in ffi.rs with an atomic type of the same layout (AtomicUsize), never a
   plain static.

## Layout contracts (LAYOUT-MANIFEST, D-X.48)

Every deliberate code or data layout of the products (64-byte entries, the classed pages, JCC padding, `.lbss`,
the start-up names window, the gettext slots page, the memchr/rawmemchr `.org` pins, path remapping) is a row of
[`layout/contracts.tsv`](../../layout/contracts.tsv): `grep -P '^MEMCHR-SSE2-PIN\t' layout/contracts.tsv`. `cargo xtask so`
checks every row on the products it built (`cargo xtask layout-check [<products dir>]` by hand); `cargo xtask static`
checks the rows against `plan/07-decisions/` and the `LAYOUT(<ID>)` tags at the source directives. Changing a
row changes a decision: see D-X.48 in `plan/07-decisions/x-implementation-decisions.md`.
