/* Spec §22.2 (default thread attributes) and D-22.31, after a dynamic start: the default thread
 * stack size is the RLIMIT_STACK soft limit taken at start-up, so a program that installs a
 * seccomp filter forbidding prlimit64, getrlimit, setrlimit and uname (chrony's `-F 1` lists none
 * of prlimit64's kind; Aqours' report of 2026-12-06) can still create threads with default
 * attributes and read the default attributes, and a setrlimit(RLIMIT_STACK) after start-up leaves
 * the default for new threads as it was. The check is stack_sandbox.h's; s22_more runs it after
 * the static start. Run on the reference and on libniji alike (dynamic-link mode; the helper is
 * only there to select that mode). */
/* LINK-HELPERS: dlh_add */
#define _GNU_SOURCE
#include "stack_sandbox.h"

int main(void)
{
    return stack_sandbox_check();
}
