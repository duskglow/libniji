/* Heap metadata page faults (HEAP-META-DENSE, D-3.15): after one warm-up allocation (the thread
 * cache, the first segment, its first slab), the first block of each of 14 further size classes
 * is allocated, never written, and freed again by the same thread. Only the heap's own metadata
 * is touched, and the program's image and stack are mapped first (fault_count_populate), so the
 * fault delta counts metadata pages (a single-threaded free must not read the remote bitmaps'
 * pages). Prints the delta as fault_count.h reports it. */
#include <stdio.h>
#include <stdlib.h>

#include "fault_count.h"

int main(void) {
    static const size_t sizes[] = {32, 48, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448};
    void *volatile keep[sizeof sizes / sizeof sizes[0]];
    fault_count_populate();
    void *volatile warm = malloc(16);
    if (warm == NULL)
        return 1;
    long before = fault_count();
    for (size_t i = 0; i < sizeof sizes / sizeof sizes[0]; i++) {
        keep[i] = malloc(sizes[i]);
        if (keep[i] == NULL)
            return 1;
    }
    for (size_t i = 0; i < sizeof sizes / sizeof sizes[0]; i++)
        free(keep[i]);
    long after = fault_count();
    free(warm);
    if (before < 0 || after < 0)
        return 1;
    fault_count_report(after - before);
    return 0;
}
