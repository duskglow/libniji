/* Returns the C syscall layer ABI version (build/link verification probe). */
#include "niji_csys.h"

uint32_t niji_csys_abi_version(void)
{
    return NIJI_CSYS_ABI_VERSION;
}
