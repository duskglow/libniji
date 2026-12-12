/* dlopen of names longer than NAME_MAX / PATH_MAX: dlerror text and errno (DLOPEN-NAMETOOLONG).
 * probe MODE PREFIX UNIT COUNT SUFFIX: dlopen(PREFIX + UNIT*COUNT + SUFFIX, RTLD_NOW [| RTLD_NOLOAD]).
 * Prints one line: the name's length, the handle (NULL or set), errno and the dlerror text, with the
 * name shown as <NAME> and the directory named by $PROBE_DIR as <DIR>. */
#include <dlfcn.h>
#include <errno.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
static char name[16384], tmp[32768], shown[32768];
static void subst(const char *in, const char *what, const char *by, char *out, size_t cap) {
    size_t wl = strlen(what), o = 0;
    while (*in && o + 1 < cap) {
        if (wl && strncmp(in, what, wl) == 0) {
            size_t bl = strlen(by);
            if (o + bl >= cap) break;
            memcpy(out + o, by, bl);
            o += bl;
            in += wl;
        } else {
            out[o++] = *in++;
        }
    }
    out[o] = 0;
}
int main(int argc, char **argv) {
    if (argc < 6) return 2;
    size_t n = 0, ul = strlen(argv[3]);
    long count = atol(argv[4]);
    n += (size_t)snprintf(name, sizeof name, "%s", argv[2]);
    for (long i = 0; i < count && n + ul < sizeof name; i++) {
        memcpy(name + n, argv[3], ul);
        n += ul;
    }
    snprintf(name + n, sizeof name - n, "%s", argv[5]);
    int mode = RTLD_NOW | (strcmp(argv[1], "noload") == 0 ? RTLD_NOLOAD : 0);
    errno = 0;
    void *h = dlopen(name, mode);
    int e = errno;
    const char *t = dlerror();
    subst(t ? t : "(no text)", name, "<NAME>", tmp, sizeof tmp);
    const char *dir = getenv("PROBE_DIR");
    subst(tmp, dir ? dir : "", "<DIR>", shown, sizeof shown);
    printf("len=%zu handle=%s errno=%d(%s) text=%s\n", strlen(name), h ? "set" : "NULL", e, e ? strerror(e) : "0", shown);
    return 0;
}
