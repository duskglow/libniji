/* Helper of s12_fortify_printf_dso (s0_6_c0_5_0, s12_6_c_2): a shared object supplying read-only
 * and writable `%n` / `%wf32n` format strings and fortified calls using them. */
#undef _FORTIFY_SOURCE
#include <stddef.h>
#include <stdint.h>
#include <wchar.h>

extern int __snprintf_chk(char *, size_t, int, size_t, const char *, ...);
extern int __swprintf_chk(wchar_t *, size_t, int, size_t, const wchar_t *, ...);

#ifndef PF_DSO_PREFIX
#define PF_DSO_PREFIX pf_dso_start
#endif
#define PF_CAT2(a, b) a##b
#define PF_CAT(a, b) PF_CAT2(a, b)

static const char ro_n[] = "ab%n";
static const char ro_wf32n[] = "ab%wf32n";
static const wchar_t wro_n[] = L"ab%n";
static const wchar_t wro_wf32n[] = L"ab%wf32n";
static char rw_n[] = "ab%n";
static char rw_wf32n[] = "ab%wf32n";

const char *PF_CAT(PF_DSO_PREFIX, _ro_n)(void) { return ro_n; }
const char *PF_CAT(PF_DSO_PREFIX, _ro_wf32n)(void) { return ro_wf32n; }
const wchar_t *PF_CAT(PF_DSO_PREFIX, _wro_n)(void) { return wro_n; }
const wchar_t *PF_CAT(PF_DSO_PREFIX, _wro_wf32n)(void) { return wro_wf32n; }
char *PF_CAT(PF_DSO_PREFIX, _rw_n)(void) { return rw_n; }
char *PF_CAT(PF_DSO_PREFIX, _rw_wf32n)(void) { return rw_wf32n; }

int PF_CAT(PF_DSO_PREFIX, _call_ro_n)(int *out)
{
    char b[16];
    return __snprintf_chk(b, sizeof b, 1, sizeof b, ro_n, out);
}

int PF_CAT(PF_DSO_PREFIX, _call_ro_wf32n)(int_fast32_t *out)
{
    char b[16];
    return __snprintf_chk(b, sizeof b, 1, sizeof b, ro_wf32n, out);
}

int PF_CAT(PF_DSO_PREFIX, _call_wro_wf32n)(int_fast32_t *out)
{
    wchar_t b[16];
    return __swprintf_chk(b, 16, 1, 16, wro_wf32n, out);
}
