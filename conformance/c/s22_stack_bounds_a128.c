/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread, including its stack
 * bounds) and D-22.32, after the static start: stack_bounds.h's check with a 24-byte TLS block
 * aligned to 128, so explicit sizes report rounded down to 128 (3000000 reports 2999936).
 * s22_stack_bounds runs it with 4 bytes aligned to 4, s22_stack_bounds_dyn after the dynamic start. */
#define STACK_BOUNDS_NIJI 1
#define SB_TLS_SIZE 24
#define SB_TLS_ALIGN 128
#include "stack_bounds.h"

int main(void)
{
    return stack_bounds_check();
}
