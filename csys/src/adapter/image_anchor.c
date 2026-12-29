/* Static-PIE pre-relocation image anchor (D-27.10): non-weak hidden `__ehdr_start` emits a
 * RIP-relative load with no GOT relocation (checked by `cargo xtask so` on this sole-purpose
 * member). */
#include <stdint.h>

#ifdef NIJI_RUNTIME
extern const char __ehdr_start[] __attribute__((visibility("hidden")));

/* The run-time address of the ELF header of the image this object is linked into. */
uintptr_t niji_link_image_header(void) { return (uintptr_t)__ehdr_start; }
#endif
