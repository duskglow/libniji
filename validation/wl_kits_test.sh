#!/bin/bash
# LAB-ONLY: this script drives the project's own test hosts and is not needed to build or test libniji.
# Self-test of the kit table's output column (validation/wl_kits.py, WL-NIGHTLY-1121; no spec clause: measurement
# tooling). Fixture raw rows, no build, under a second:
#   1. equal md5s print SAME;
#   2. a differing output whose fingerprint wl_known_diffs.tsv allows for the workload prints KNOWN(sk,dk) and is not
#      counted as unexplained;
#   3. the same workload with a changed fingerprint prints DIFF and is counted as unexplained;
#   4. a differing output without a fingerprint row (an older raw file) prints DIFF(s!,d!);
#   5. with no --known the repository's wl_known_diffs.tsv is read (its ls-l-enUS row allows its fingerprint).
#   6. the release scope (D-X.207): the pinned host and input give RELEASE VERDICT, any other ADVISORY;
#   7. the tree check (match; differs on content, extra, missing or link target; absent; a stable order fingerprint); 8. sed-s's note under its row.
set -u
here=$(cd "$(dirname "$0")" && pwd)
K=$here/wl_kits.py
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
pass=0; fail=0
check() { if [ "$2" = "$3" ]; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "FAIL $1: expected [$2] got [$3]"; fi; }
T=$'\t'
printf 'workload\tfingerprint\treason\tdecision_ref\n# a comment\nwa\t4:aaaaaaaaaaaa\ttest row\tD-test\n' > "$tmp/known.tsv"
raw=$tmp/raw.tsv
: > "$raw"
for w in same wa wb old; do
    for c in glibc static dynamic; do
        printf 'run\t%s\t%s\t1\t100\t10\t50\t1.0\t1000\n' "$w" "$c" >> "$raw"
    done
done
for c in glibc static dynamic; do printf 'start\tp\t%s\t1\t100\t10\t50\n' "$c" >> "$raw"; done
printf 'md5\tsame\tglibc\tm1\nmd5\tsame\tstatic\tm1\nmd5\tsame\tdynamic\tm1\n' >> "$raw"
printf 'md5\twa\tglibc\tm1\nmd5\twa\tstatic\tm2\nmd5\twa\tdynamic\tm2\ndfp\twa\tstatic\t4:aaaaaaaaaaaa\ndfp\twa\tdynamic\t4:aaaaaaaaaaaa\n' >> "$raw"
printf 'md5\twb\tglibc\tm1\nmd5\twb\tstatic\tm2\nmd5\twb\tdynamic\tm1\ndfp\twb\tstatic\t4:aaaaaaaaaaaa\n' >> "$raw"
printf 'md5\told\tglibc\tm1\nmd5\told\tstatic\tm2\nmd5\told\tdynamic\tm3\n' >> "$raw"
out=$(python3 "$K" "$raw" --known "$tmp/known.tsv")
row() { echo "$out" | awk -v w="$1" '$1 == w {print $NF}'; }
check "equal outputs SAME" "SAME" "$(row same)"
check "known fingerprint KNOWN" "KNOWN(sk,dk)" "$(row wa)"
check "fingerprint allowed for another workload only is unexplained" "DIFF(s!,d=)" "$(row wb)"
check "no fingerprint row DIFF" "DIFF(s!,d!)" "$(row old)"
check "unexplained count" "2  wb, old" "$(echo "$out" | grep '^output differs from glibc, unexplained' | sed 's/.*: //')"
check "known count" "1  wa" "$(echo "$out" | grep '^output differs from glibc, known' | sed 's/.*: //')"
# 5. the repository's list: its ls-l-enUS fingerprint is allowed, one character changed is not.
fp=$(awk -F'\t' '$1 == "ls-l-enUS" {print $2}' "$here/wl_known_diffs.tsv")
sed "s/\twa\t/\tls-l-enUS\t/; /^dfp/d" "$raw" > "$tmp/raw2.tsv"
printf 'dfp\tls-l-enUS\tstatic\t%s\ndfp\tls-l-enUS\tdynamic\t%sx\n' "$fp" "$fp" >> "$tmp/raw2.tsv"
out=$(python3 "$K" "$tmp/raw2.tsv")
check "repository list read by default" "DIFF(sk,d!)" "$(row ls-l-enUS)"
[ -n "$fp" ] || { fail=$((fail + 1)); echo "FAIL no ls-l-enUS row in wl_known_diffs.tsv"; }
# 6. the rule names its host and input (D-X.207): the pinned CPU, tree.tar sha256, a matching tree and the pinned order
#    give RELEASE VERDICT and unmarked INVIOLABLE lines; each one changed (or none recorded) gives ADVISORY naming it.
pcpu=$(python3 "$K" --pinned | awk -F'\t' '$1 == "cpu" {print $2}')
psha=$(python3 "$K" --pinned | awk -F'\t' '$1 == "sha256" {print $2}')
pord=$(python3 "$K" --pinned | awk -F'\t' '$1 == "order" {print $2}')
scoped() {  # cpu sha check order -> "<scope verdict>|<INVIOLABLE lines marked ADVISORY>"
    { printf 'host\tcpu\t%s\ninput\ttree.tar\t%s\t%s\t%s\n' "$1" "$2" "$3" "$4"; cat "$raw"; } > "$tmp/raw3.tsv"
    o=$(python3 "$K" "$tmp/raw3.tsv" --known "$tmp/known.tsv")
    echo "$(echo "$o" | grep '^release scope' | sed 's/.*: \(RELEASE VERDICT\|ADVISORY\).*/\1/')|$(echo "$o" | grep -c 'INVIOLABLE rule.*\[ADVISORY')"
}
check "pinned host and input: release verdict" "RELEASE VERDICT|0" "$(scoped "$pcpu" "$psha" match "$pord")"
check "another CPU: advisory" "ADVISORY|2" "$(scoped "Intel(R) Xeon(R) Platinum 8151 CPU @ 3.40GHz" "$psha" match "$pord")"
check "another tree.tar: advisory" "ADVISORY|2" "$(scoped "$pcpu" "${psha%?}0" match "$pord")"
check "tree differs from tree.tar: advisory" "ADVISORY|2" "$(scoped "$pcpu" "$psha" differs:3 "$pord")"
check "another directory order: advisory" "ADVISORY|2" "$(scoped "$pcpu" "$psha" match 0123456789abcdef)"
o=$(python3 "$K" "$raw" --known "$tmp/known.tsv")
check "no host or input rows: advisory" "ADVISORY (host CPU not recorded; input tree not recorded" "$(echo "$o" | grep '^release scope' | grep -o 'ADVISORY (host CPU not recorded; input tree not recorded')"
o=$(scoped "$pcpu" "$psha" match 0123456789abcdef; python3 "$K" "$tmp/raw3.tsv" --known "$tmp/known.tsv" | grep '^release scope')
check "the advisory names the order" "1" "$(echo "$o" | grep -c 'directory order 0123456789abcdef is not the pinned')"
# 7. the tree check: an extracted tree equals its tar (files, a hard link, a symbolic link, nested directories);
#    a changed size, an extra file, a missing file or another link target is "differs"; the order fingerprint is
#    the same for the same tree and changes with its names (never a fixed value: it depends on the file system).
mkdir -p "$tmp/src/include/sys" "$tmp/src/share/man/man1"
printf 'a\n' > "$tmp/src/include/a.h"; printf 'bb\n' > "$tmp/src/include/sys/b.h"; printf 'm\n' > "$tmp/src/share/man/man1/x.1"
ln "$tmp/src/include/a.h" "$tmp/src/include/hard.h"; ln -s sys/b.h "$tmp/src/include/sym.h"
tar -cf "$tmp/t.tar" -C "$tmp/src" include share/man
mkdir "$tmp/x" && tar -xf "$tmp/t.tar" -C "$tmp/x"
tc() { python3 "$K" --tree-check "$tmp/t.tar" "$tmp/x" | cut -f"$1"; }
check "extracted tree matches" "match" "$(tc 1)"
o1=$(tc 2)
check "order fingerprint is stable" "$o1" "$(tc 2)"
printf 'ab\n' > "$tmp/x/include/sys/b.h"
check "changed content (same size) differs" "differs:1" "$(tc 1)"
printf 'bb\n' > "$tmp/x/include/sys/b.h"; printf 'e\n' > "$tmp/x/include/extra.h"
check "extra file differs" "differs:1" "$(tc 1)"
[ "$(tc 2)" != "$o1" ] && pass=$((pass + 1)) || { fail=$((fail + 1)); echo "FAIL an added name did not change the order fingerprint"; }
rm "$tmp/x/include/extra.h" "$tmp/x/share/man/man1/x.1"
check "missing file differs" "differs:1" "$(tc 1)"
printf 'm\n' > "$tmp/x/share/man/man1/x.1"; ln -sf a.h "$tmp/x/include/sym.h"
check "other link target differs" "differs:1" "$(tc 1)"
check "absent tree" "absent" "$(python3 "$K" --tree-check "$tmp/t.tar" "$tmp/none" | cut -f1)"
# 8. sed-s's launch-context note is printed on the line under its row.
sed "s/\tsame\t/\tsed-s\t/" "$raw" > "$tmp/raw4.tsv"
check "sed-s note under its row" "note sed-s: launch context" "$(python3 "$K" "$tmp/raw4.tsv" --known "$tmp/known.tsv" | grep -A1 '^sed-s ' | tail -1 | sed 's/^ *//' | cut -c1-26)"
echo "wl_kits_test: $pass passed, $fail failed"
[ "$fail" = 0 ]
