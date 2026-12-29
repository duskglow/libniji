/* Standalone `__fpu_control` member (spec §10.6, D-10.5, NIJI_RUNTIME only): defaults to 0x037f.
 * Kept alone so static definitions satisfy `runtime.c` cleanly; dynamic definitions interpose
 * and are applied by `runtime.rs::start()`. */
#include "niji_csys.h"

#ifdef NIJI_RUNTIME
unsigned short __fpu_control = 0x037f;
#endif
