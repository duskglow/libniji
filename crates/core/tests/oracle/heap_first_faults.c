/* The heap's first allocation (HEAP-FIRST-USE, D-3.19): the faults of a process's first
 * malloc(16) (the thread cache, the registries, the first segment's metadata, the block's slab
 * page). The program's image and stack are mapped first (fault_count_populate), so only the heap's
 * own pages are counted. Prints the delta as fault_count.h reports it. */
#include <stdio.h>
#include <stdlib.h>

#include "fault_count.h"

int main(void) {
    fault_count_populate();
    long before = fault_count();
    if (fault_count() < 0)
        return 1;
    void *volatile p = malloc(16);
    long after = fault_count();
    if (p == NULL || before < 0 || after < 0)
        return 1;
    free(p);
    fault_count_report(after - before);
    return 0;
}
