/* A bare program at the end of its start (D-3.36; docs/plans/MEM-FOOTPRINT.md rows R1 and R2): one malloc(1) and
 * one printf of the block's address, then it stops itself so that the caller reads its /proc/<pid>/smaps while
 * everything start-up and the first allocation mapped is still there. Killed by the caller after. */
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>

int main(void) {
    void *p = malloc(1);
    if (p == NULL)
        return 1;
    printf("%p\n", p);
    fflush(stdout);
    kill(getpid(), SIGSTOP);
    free(p);
    return 0;
}
