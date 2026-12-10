#!/bin/sh
# Census of the patterns each pillar retires (read-only; counts over crates/*/src, tests excluded).
cd "$1" || exit 2
src() { find crates -path '*/tests' -prune -o -path '*/benches' -prune -o -name '*.rs' -print; }
cnt() { src | xargs grep -E -c "$1" 2>/dev/null | awk -F: '{s+=$2; if ($2>0) f++} END {printf "%d sites in %d files", s, f}'; }
echo "P1 strz::strz( calls:            $(cnt 'strz::strz\(')"
echo "P1 strz( (any path) calls:      $(cnt '\bstrz\(')"
echo "P1 strz_n( calls:               $(cnt 'strz_n\(')"
echo "P1 wcsz( calls:                 $(cnt '\bwcsz\(')"
echo "P1 strz_mut/strz0 etc:          $(cnt 'strz_mut\(|strz0\(|strz_nul\(')"
echo "P1 *_HEAD consts in boundary:   $(grep -rEn 'const [A-Z_]*HEAD[A-Z_]*: usize' crates/boundary/src | wc -l)"
grep -rEn 'const [A-Z_]*HEAD[A-Z_]*: usize' crates/boundary/src crates/core/src crates/legacy/src | sed 's/^/    /'
echo "P2 integer grammars (fn names): $(src | xargs grep -E -n 'fn (parse_i64|parse_u64|parse_i64_short|read_integer|prefix|digits|strtol_short|atoi|atol)\b' | wc -l)"
echo "P2 *_short / *_fast / *_simple / *_lone fns: $(cnt 'fn [a-z0-9_]*(_short|_fast|_simple|_lone|_quick)\b')"
src | xargs grep -E -n 'fn [a-z0-9_]*(_short|_fast|_simple|_lone|_quick)\b' | sed 's/^/    /' | head -40
echo "P3 locale::current() calls:     $(cnt 'locale::current\(\)')"
echo "P3 cpu::ready() calls:          $(cnt 'cpu::ready\(\)')"
echo "P3 memo/cache statics:          $(cnt 'static [A-Z_]*(MEMO|CACHE|CACHED|ONCE|SEEN)[A-Z_]*:')"
src | xargs grep -E -n 'static [A-Z_]*(MEMO|CACHE|CACHED|ONCE|SEEN)[A-Z_]*:' | sed 's/^/    /' | head -30
echo "P3 struct *Memo / *Cache types: $(cnt 'struct [A-Za-z]*(Memo|Cache)\b')"
src | xargs grep -E -n 'struct [A-Za-z]*(Memo|Cache)\b' | sed 's/^/    /' | head -30
echo "P4 KStr literal scans (from_nul_terminated(b\"...)): $(cnt 'from_nul_terminated\(b"')"
src | xargs grep -E -n 'from_nul_terminated\(b"' | sed 's/^/    /'
echo "P4 .len() of a byte literal at run time: $(cnt 'b"[^"]*"\.len\(\)')"
echo "P5 hand-kept lists:"
ls -la $(git ls-files | grep -E 'startup-state|startup.*\.list|hot.*\.list|cold.*\.list|\.list$') 2>/dev/null | awk '{print "    " $5 " bytes " $9}'
for f in $(git ls-files | grep -E '\.list$'); do echo "    $f: $(grep -cv '^#' "$f") entries"; done
echo "P6 single-thread checks:        $(cnt 'single_thread|SINGLE_THREAD|is_multithreaded|multithreaded\(\)|threads_started|MULTI')"
src | xargs grep -E -o 'fn [a-z_]*(single|multi)[a-z_]*' | sort | uniq -c | sort -rn | head -12 | sed 's/^/    /'
echo "P6 lock-or-not branches (if .*single|multi):  $(cnt 'if .*(single|multi)')"
echo "P6 no-alloc contexts (fork child, signal):   $(cnt 'async.signal.safe|AS-safe|no allocation|must not allocate')"
