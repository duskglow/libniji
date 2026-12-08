/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread, including its stack
 * bounds) and D-22.32, after a dynamic start: stack_bounds.h's check with a 24-byte TLS block
 * aligned to 128 (s22_stack_bounds and s22_stack_bounds_a128 run it after the static start). Run on
 * the reference and on libniji alike (dynamic-link mode; the helper is only there to select that
 * mode); the TLS-block check runs where libniji's native ABI is found. */
/* LINK-HELPERS: dlh_add */
#define STACK_BOUNDS_NIJI -1
#define SB_TLS_SIZE 24
#define SB_TLS_ALIGN 128
#include "stack_bounds.h"

int main(void)
{
    return stack_bounds_check();
}
