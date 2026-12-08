/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread) and D-22.35, after a
 * dynamic start: sched_record.h's check (see s22_sched_record), run on the reference and on
 * libniji alike (dynamic-link mode; the helper is only there to select that mode). */
/* LINK-HELPERS: dlh_add */
#include "sched_record.h"

int main(void)
{
    return sched_record_check();
}
