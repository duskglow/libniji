/* Spec §22.2 (pthread_getattr_np: the actual attributes of a running thread, including its stack
 * bounds) and D-22.32, after the static start: the stack size and range a new thread reports, for
 * default and explicit sizes and guards, with a 4-byte TLS block aligned to 4 (team finding #4:
 * the block's alignment leaves a gap above the stack, which is not stack). The check is
 * stack_bounds.h's; s22_stack_bounds_a128 runs it with 24 bytes aligned to 128, s22_stack_bounds_dyn
 * after the dynamic start, on the reference too. */
#define STACK_BOUNDS_NIJI 1
#define SB_TLS_SIZE 4
#define SB_TLS_ALIGN 4
#include "stack_bounds.h"

int main(void)
{
    return stack_bounds_check();
}
