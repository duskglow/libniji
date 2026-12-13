/* strptime per-call counts in the C locale: the cbench_time strptime_iso row and two other common formats (a date
 * and time, and a web-server log stamp with a month name and an offset). Each call starts from a zeroed tm, as
 * cbench_time does. Run: validation/wl_percall.sh --spec validation/percall/strptime.c <wt> */
#include "percall.h"
#include <time.h>

static const char *volatile sp_in;
static const char *volatile sp_fmt;

#define SP(NAME, IN, FMT) \
CASE_LOCALE(NAME, 1000, 1, "C") { \
    sp_in = IN; sp_fmt = FMT; struct tm tm; \
    for (long i = 0; i < n; i++) { memset(&tm, 0, sizeof tm); pc_sink += strptime(sp_in, sp_fmt, &tm) != NULL; pc_sink += tm.tm_mday; } \
    PC_CHECKING { memset(&tm, 0, sizeof tm); const char *e = strptime(sp_in, sp_fmt, &tm); \
        pc_check("%d %d %d %d %d %d %d %d %d %ld", e ? (int)(e - sp_in) : -1, tm.tm_year, tm.tm_mon, tm.tm_mday, \
                 tm.tm_hour, tm.tm_min, tm.tm_sec, tm.tm_wday, tm.tm_yday, (long)tm.tm_gmtoff); } \
}
SP(strptime_iso, "2024-01-02", "%Y-%m-%d")
SP(strptime_datetime, "2024-01-02 13:45:59", "%Y-%m-%d %H:%M:%S")
SP(strptime_clf, "02/Jan/2024:13:45:59 +0100", "%d/%b/%Y:%H:%M:%S %z")
