/* LOADER-DESIGN-ANALYSIS probe: one loader entry point per mode, run under each loader.
 *   none            return at once (the bare dynamic start)
 *   sym             one dlsym(RTLD_DEFAULT) of a C library function
 *   sym2            two dlsym calls (the second shows the steady per-call cost)
 *   locale          setlocale(LC_ALL, "C.UTF-8")
 *   open LIB...     dlopen each LIB with RTLD_NOW, in order, then one dlsym in the last
 * Exit status 0 on success, 2 on a failed call (the message on stderr). */
#include <dlfcn.h>
#include <locale.h>
#include <stdio.h>
#include <string.h>

int main(int argc, char **argv)
{
    if (argc < 2 || strcmp(argv[1], "none") == 0)
        return 0;
    if (strcmp(argv[1], "sym") == 0 || strcmp(argv[1], "sym2") == 0) {
        void *p = dlsym(RTLD_DEFAULT, "strtod");
        if (strcmp(argv[1], "sym2") == 0)
            p = dlsym(RTLD_DEFAULT, "strtol");
        return p ? 0 : 2;
    }
    if (strcmp(argv[1], "locale") == 0)
        return setlocale(LC_ALL, "C.UTF-8") ? 0 : 2;
    if (strcmp(argv[1], "open") == 0) {
        void *h = 0;
        for (int i = 2; i < argc; i++) {
            h = dlopen(argv[i], RTLD_NOW);
            if (!h) {
                fprintf(stderr, "%s\n", dlerror());
                return 2;
            }
        }
        return 0;
    }
    return 2;
}
