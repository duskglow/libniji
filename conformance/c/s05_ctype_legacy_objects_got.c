/* CTYPE-OBJECTS-SETLOCALE (spec §5.1 ⚑ COMPAT, clause s0_6_c0_6_0; spec/behaviour/ctype-objects.md; D-5.13): an old
 * binary that reaches the six legacy ctype objects through its GOT, with no COPY of them (as position-independent
 * code does), reads the library's own objects, and those follow the global LC_CTYPE too: after
 * setlocale(LC_ALL, "C.UTF-8") the 16-bit ones equal *__ctype_*_loc(), and back in "C" they equal them again.
 * The program binds the names at GLIBC_2.2.5 and loads each object's address with a GOTPCREL load (no absolute
 * reference, so the link makes no COPY relocation). Run on the reference and on libniji alike.
 * Each failed check prints FAIL and the line; the exit status is the number of failures (capped). */
/* LINK-HELPERS: dlh_add */
#define _GNU_SOURCE
#include <ctype.h>
#include <locale.h>
#include <stdio.h>

#define BIND(local, sym) __asm__(".symver " #local "," #sym "@GLIBC_2.2.5")
extern const void *g_b; BIND(g_b, __ctype_b);
extern const void *g_tl; BIND(g_tl, __ctype_tolower);
extern const void *g_tu; BIND(g_tu, __ctype_toupper);
extern const void *g_b32; BIND(g_b32, __ctype32_b);
extern const void *g_tl32; BIND(g_tl32, __ctype32_tolower);
extern const void *g_tu32; BIND(g_tu32, __ctype32_toupper);

/* The address of object `sym` from the GOT. */
#define GOT(sym) ({ const void **p_; __asm__("movq " #sym "@GOTPCREL(%%rip), %0" : "=r"(p_)); p_; })

static int fails;
#define CHECK(cond) do { if (!(cond)) { if (fails < 20) printf("FAIL line %d\n", __LINE__); fails++; } } while (0)

int main(void)
{
    const void **obj[6] = {GOT(g_b), GOT(g_tl), GOT(g_tu), GOT(g_b32), GOT(g_tl32), GOT(g_tu32)};
    const void *c[6];
    for (int i = 0; i < 6; i++) c[i] = *obj[i];
    CHECK(setlocale(LC_ALL, "C.UTF-8") != NULL);
    CHECK(*obj[0] == (const void *)*__ctype_b_loc());
    CHECK(*obj[1] == (const void *)*__ctype_tolower_loc());
    CHECK(*obj[2] == (const void *)*__ctype_toupper_loc());
    for (int i = 0; i < 3; i++) CHECK(*obj[i] != c[i]);
    for (int i = 3; i < 6; i++) CHECK(*obj[i] != NULL);
    CHECK(setlocale(LC_ALL, "C") != NULL);
    CHECK(*obj[0] == (const void *)*__ctype_b_loc());
    CHECK(*obj[1] == (const void *)*__ctype_tolower_loc());
    CHECK(*obj[2] == (const void *)*__ctype_toupper_loc());
    if (fails == 0) printf("ok\n");
    return fails > 100 ? 100 : fails;
}
