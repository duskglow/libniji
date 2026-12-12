#!/bin/sh
# For every entry of the system's loader cache (ldconfig -p): does the key equal the DT_SONAME of
# the object it names? Prints the counts and every mismatch. Read-only.
total=0; same=0; none=0; diff=0
ldconfig -p | sed -n 's/^\t\([^ ]*\) (\([^)]*\)) => \(.*\)$/\1 \3/p' > /tmp/tfd-soname.$$
while read -r key path; do
    total=$((total + 1))
    so=$(readelf -dW "$path" 2>/dev/null | sed -n 's/.*(SONAME).*\[\(.*\)\]/\1/p')
    if [ -z "$so" ]; then none=$((none + 1)); echo "NOSONAME $key $path"
    elif [ "$so" = "$key" ]; then same=$((same + 1))
    else diff=$((diff + 1)); echo "DIFF $key $path soname=$so"
    fi
done < /tmp/tfd-soname.$$
rm -f /tmp/tfd-soname.$$
echo "entries=$total key==soname=$same no_soname=$none differ=$diff"
