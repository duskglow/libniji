#!/bin/sh
# tools/deb/changelog.sh [CHANGELOG]: what debian/rules builds, read from debian/changelog (default).
#
# Prints one line: COMMIT SOURCE-VERSION SOURCE-TIMESTAMP [SUFFIX]
#   COMMIT, SOURCE-VERSION, SOURCE-TIMESTAMP  the snapshot's entry (tools/deb/source.sh writes it): the
#                    first entry that is not binary-only, which must name a libniji commit; its 40-digit
#                    commit id, version and time.
#   SUFFIX           a binNMU's: the top entry's version is SOURCE-VERSION with SUFFIX appended (for example
#                    sbuild --append-to-version=+0yohane1 gives +0yohane1); absent in a plain build.
# The entries above the snapshot's are binary-only (deb-changelog(5): `binary-only=yes`, an automatic rebuild
# whose only change is the changelog entry); a sourceful entry there is an error, since the commit would no
# longer name the files. The top version must extend the snapshot's by a suffix a Debian revision may end
# with (+, then letters, digits, `.`, `+` and `~`; no `-`, which would move the revision).
set -eu
export LC_ALL=C
log=${1:-debian/changelog}
dpkg-parsechangelog -l "$log" --all --format rfc822 | awk '
function die(m) { print "tools/deb/changelog.sh: " m > "/dev/stderr"; bad = 1; exit 1 }
function field(name,   i, n, l) {
    n = split($0, l, "\n")
    for (i = 1; i <= n; i++) if (index(l[i], name ": ") == 1) return substr(l[i], length(name) + 3)
    return ""
}
BEGIN { RS = "" }
{
    v = field("Version")
    if (top == "") top = v
    # A binNMU entry is skipped even when its text names a commit: it changes no source.
    if (field("Binary-Only") == "yes") next
    if (!match($0, /libniji commit [0-9a-f]+/))
        die("entry " v ", the first that is not binary-only, names no libniji commit (tools/deb/source.sh writes it)")
    c = substr($0, RSTART + 15, RLENGTH - 15)
    if (length(c) != 40) die("entry " v ": libniji commit " c " is not a full 40-digit id")
    found = 1
    exit 0
}
END {
    if (bad) exit 1
    if (!found) { print "tools/deb/changelog.sh: no entry names a libniji commit (tools/deb/source.sh writes it)" > "/dev/stderr"; exit 1 }
    s = ""
    if (top != v) {
        if (index(top, v) != 1) { print "tools/deb/changelog.sh: version " top " does not extend the snapshot version " v > "/dev/stderr"; exit 1 }
        s = substr(top, length(v) + 1)
        if (s !~ /^\+[A-Za-z0-9.+~]+$/) { print "tools/deb/changelog.sh: binNMU suffix " s " of " top ": + then letters, digits, ., + or ~" > "/dev/stderr"; exit 1 }
    }
    print c " " v " " field("Timestamp") (s == "" ? "" : " " s)
}'
