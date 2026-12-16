/* Spec §22.2 (pthread_getattr_np) and D-22.40, after a dynamic start: affinity_sandbox.h's check
 * (see s22_getattr_affinity), run on the reference and on libniji alike (dynamic-link mode; the
 * helper is only there to select that mode). */
/* LINK-HELPERS: dlh_add */
#include "affinity_sandbox.h"

int main(void)
{
    return affinity_sandbox_check();
}
