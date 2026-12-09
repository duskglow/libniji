# Rebuild the main nextest run's schedule from per-test durations (the log has no start times).
# Order: priority (nextest.toml overrides) then binary id, test name; 24 slots; the privileged group one at a time;
# threads-required 4 for the special_ld/f128 products. Validated by comparing the simulated end with `Summary`.
import re, sys, heapq
PRIV = set("admin_products catalogs_products dns_products fstree_products mntent_products netdb_products noproc_products nscache_products patterns_products posixipc_products process_products syslog_products terminals_products users_products".split())
P100 = PRIV | {"aio_products"}
P90 = [
 (None, r"^pattern::regex::plain_tests::required_strings_are_in_every_match_"),
 (None, r"^pattern::regex::plain_tests::leading_strings_agree_with_the_engine_"),
 (None, r"^pattern::regex_oracle_diff::the_optimized_engine_agrees_with_the_oracle_on_(random_patterns|the_record)_"),
 ("strstr_find", r"^str(case)?str_matches_a_naive_search"),
 ("small_compare", r"^compares_match_a_byte_loop_at_every_size_alignment_and_difference_in_each_build_"),
 ("special_cr", r"^long_double_bessel_functions_are_correctly_rounded_"),
 ("complex_ld_cr_products", r"^complex_long_double_functions_against_the_reference_and_the_oracle_s"),
 ("casecmp_avx2", r"^casecmp_equals_the_path_of_before_at_every_alignment_pair_length_and_difference$"),
 (None, r"^affected::tests::csys_assembly_selects_the_users_of_its_symbols$"),
 (None, r"^affected::tests::csys_falls_back_to_full_when_unsure$"),
 (None, r"^bench::tests::counters_files_hold_only_their_own_runs_rows$"),
 (None, r"^fast32::tests::inverse_trig_cores_are_within_their_bounds$"),
 ("fast_gamma", r"^double_gamma_(kernels_stay_within_their_bounds_and_rarely_fall_back|fast_tier_rounds_correctly)"),
 ("complex_f128_products", r"^complex_f128_functions_against_the_reference_and_the_oracle_s"),
 ("complex_products", r"^complex_functions_against_the_reference_and_the_oracle_s"),
 ("special_ld_products", r"^long_double_special_functions_against_the_reference_s"),
 ("special_f128_products", r"^float128_special_functions_against_the_reference_s"),
 ("special_products", r"^special_functions_on_special_operands$"),
 ("regex_subpatterns", r"^back_references_over_unary_strings_finish$"),
 ("heap_threads", r"^statistics_never_read_below_the_blocks_live_throughout$"),
 ("core_contracts", r"^mutex_stress_mixed_entry_points_lose_no_update$"),
]
W4 = {"special_ld_products", "special_f128_products"}
LINE = re.compile(r"^\s+(PASS|FAIL|LEAK|SIGSEGV|SIGABRT)\s+\[\s*([\d.]+)s\]\s+\(\s*\d+/\d+\)\s+(\S+)\s+(.+?)\s*$")


def run(path, T=24, thr=8):
    tests = []
    on = False
    wall = float("nan")
    for l in open(path, errors="replace"):
        if "Starting " in l and "tests across" in l:
            on = True
            continue
        if on and "Summary [" in l:
            wall = float(re.search(r"Summary \[\s*([\d.]+)s", l).group(1))
            break
        if on:
            m = LINE.match(l)
            if m:
                tests.append((m.group(3), m.group(4), float(m.group(2))))
    items = []
    for b, n, d in tests:
        binname = b.split("::", 1)[1] if "::" in b else b
        pr = 100 if binname in P100 else (90 if any((bb is None or bb == binname) and re.search(rx, n) for bb, rx in P90) else 0)
        items.append((-pr, b, n, d, 4 if binname in W4 else 1, binname in PRIV))
    items.sort(key=lambda x: (x[0], x[1], x[2]))
    t = 0.0
    free = T
    priv_busy = False
    running = []
    pend = list(items)
    events = []
    while pend or running:
        started = True
        while started:
            started = False
            for i, it in enumerate(pend):
                if it[5] and priv_busy:
                    continue
                if it[4] > free:
                    break
                pend.pop(i)
                free -= it[4]
                priv_busy |= it[5]
                heapq.heappush(running, (t + it[3], it[4], it[5], it[1] + " " + it[2]))
                started = True
                break
        events.append((t, len(running), T - free))
        if not running:
            break
        e, w, p, name = heapq.heappop(running)
        t = e
        free += w
        if p:
            priv_busy = False
        while running and running[0][0] == t:
            e, w, p, name = heapq.heappop(running)
            free += w
            if p:
                priv_busy = False
    end = t
    below = 0.0
    idle_ts = 0.0
    tail_start = None
    for (a, n, u), (b, _, _) in zip(events, events[1:]):
        if n < thr:
            below += b - a
            idle_ts += (T - u) * (b - a)
            if tail_start is None:
                tail_start = a
    print(f"{path.split('/')[-1][8:27]}: tests {len(tests)} sum {sum(x[2] for x in tests):.0f} test-s; Summary {wall:.0f} s; "
          f"simulated {end:.0f} s; <{thr} running: {below:.0f} s (from {tail_start:.0f} s), idle thread-s in it {idle_ts:.0f}")


for p in sys.argv[1:]:
    run(p)
