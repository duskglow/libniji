/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread) and D-22.35, after
 * the static start: the policy and priority pthread_getattr_np reports come from the record kept
 * per thread, with no system call (a seccomp filter killing sched_getscheduler and
 * sched_getparam does not end the program). The check is sched_record.h's;
 * s22_sched_record_dyn runs it after the dynamic start, on the reference too. */
#include "sched_record.h"

int main(void)
{
    return sched_record_check();
}
