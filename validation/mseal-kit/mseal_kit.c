/* mseal_kit: the program the sealing measurement kit (run.sh, README.md) counts. It sets the first N of LC_CTYPE,
 * LC_COLLATE and LC_TIME (N = 1, 2 or 3), or LC_ALL ("all"), to one locale, or LC_ALL to "" ("env": every
 * category from the environment, LC_ALL=LOCALE in the kit), and exits; each category a locale
 * keeps in its own file maps one more locale file, and each newly mapped file is sealed where libniji seals.
 *
 *   mseal_kit 1|2|3|all|env LOCALE [maps]
 *
 * With "maps" it prints how many distinct locale files the process has mapped (lines of /proc/self/maps under a
 * directory named "locale"), so a run shows what it measured; the counted runs never pass it.
 * Exit 0: every setlocale succeeded; 2: one failed (the locale is not installed); 1: bad arguments. */
#include <locale.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int mapped_locale_files(void) {
    FILE *f = fopen("/proc/self/maps", "r");
    char line[4096], last[4096] = "";
    int n = 0;
    if (!f) return -1;
    while (fgets(line, sizeof line, f)) {
        char *path = strchr(line, '/');
        if (!path || !strstr(path, "/locale")) continue;
        if (strcmp(path, last) != 0) n++;  /* one file maps once; a new path is a new file */
        snprintf(last, sizeof last, "%s", path);
    }
    fclose(f);
    return n;
}

int main(int argc, char **argv) {
    static const int cats[] = { LC_CTYPE, LC_COLLATE, LC_TIME };
    if (argc < 3) return 1;
    if (strcmp(argv[1], "env") == 0) {
        if (!setlocale(LC_ALL, "")) return 2;
    } else if (strcmp(argv[1], "all") == 0) {
        if (!setlocale(LC_ALL, argv[2])) return 2;
    } else {
        int n = atoi(argv[1]);
        if (n < 1 || n > 3) return 1;
        for (int i = 0; i < n; i++)
            if (!setlocale(cats[i], argv[2])) return 2;
    }
    if (argc > 3 && strcmp(argv[3], "maps") == 0) printf("locale files mapped: %d\n", mapped_locale_files());
    return 0;
}
