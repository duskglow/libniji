#include <time.h>
/* Start-up plus one clock call: under D-3.20, only a process allowed several NUMA nodes queries its
   node during heap initialisation, so on a one-node build host start-up alone does not reach the vDSO
   lookup or niji_machine_vcall3. Calling time(0) here keeps them in the hot group on every build host
   for a program's first time, gettimeofday or getcpu call. */
static time_t (*volatile time_fn)(time_t *) = time;
int main(void) { return time_fn(0) > 0 ? 0 : 1; }
