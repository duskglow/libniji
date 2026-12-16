/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread, including its stack
 * bounds) and D-22.40, after the static start: under a seccomp filter answering sched_getaffinity
 * with ENOSYS, pthread_getattr_np returns 0 with the stack and leaves the affinity unset; EPERM is
 * returned. The check is affinity_sandbox.h's; s22_getattr_affinity_dyn runs it after the dynamic
 * start, on the reference too. */
#include "affinity_sandbox.h"

int main(void)
{
    return affinity_sandbox_check();
}
