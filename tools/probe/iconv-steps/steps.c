/* steps.c: iconv black-box step probe (spec/encoding/iconv-stateful.md). One case per stdin line:
 *   FROM TO CHUNK OUTROOM HEX
 * CHUNK 0: whole input in one call; else the input arrives CHUNK bytes at a time (unconsumed bytes
 * kept, as a streaming reader does). OUTROOM: output room per call (0: 4096). HEX: input ("-": none).
 * Prints per call: consumed bytes, result (count or errno name), output hex; then the flush. */
#include <errno.h>
#include <iconv.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static const char *en(int e) {
    return e == EILSEQ ? "EILSEQ" : e == EINVAL ? "EINVAL" : e == E2BIG ? "E2BIG" : "E?";
}

static void hex(const unsigned char *p, size_t n) {
    for (size_t i = 0; i < n; i++) printf("%02X", p[i]);
}

int main(void) {
    char line[16384];
    while (fgets(line, sizeof line, stdin)) {
        char from[128], to[128], hx[16000];
        unsigned froom = 0;
        unsigned chunk, room;
        line[strcspn(line, "\n")] = 0;
        if (sscanf(line, "%127s %127s %u %u %15999s %u", from, to, &chunk, &room, hx, &froom) < 5) continue;
        unsigned char in[8000];
        size_t n = 0;
        if (strcmp(hx, "-") != 0)
            for (size_t i = 0; hx[i] && hx[i + 1]; i += 2) {
                unsigned v;
                sscanf(hx + i, "%2x", &v);
                in[n++] = (unsigned char)v;
            }
        if (room == 0) room = 4096;
        printf("%s %s %u %u %s =>", from, to, chunk, room, hx);
        iconv_t cd = iconv_open(to, from);
        if (cd == (iconv_t)-1) {
            printf(" NOOPEN %s\n", en(errno));
            continue;
        }
        unsigned char pend[8000];
        size_t have = 0, fed = 0;
        int stop = 0, calls = 0;
        while (!stop && calls < 200) {
            size_t take = chunk ? chunk : n;
            if (fed < n) {
                if (take > n - fed) take = n - fed;
                memcpy(pend + have, in + fed, take);
                have += take;
                fed += take;
            } else if (have == 0) break;
            for (;;) {
                unsigned char out[4096];
                char *ip = (char *)pend, *op = (char *)out;
                size_t il = have, ol = room;
                size_t r = iconv(cd, &ip, &il, &op, &ol);
                int e = r == (size_t)-1 ? errno : 0;
                calls++;
                printf(" [%zu ", have - il);
                if (e) printf("%s ", en(e)); else printf("%zu ", r);
                hex(out, (size_t)(op - (char *)out));
                printf("]");
                memmove(pend, ip, il);
                have = il;
                if (e == E2BIG && calls < 200) continue;
                if (e == EILSEQ) stop = 1;
                if (e == EINVAL && fed >= n) { printf(" left=%zu", have); stop = 1; }
                break;
            }
            if (fed >= n && have == 0) break;
        }
        unsigned char out[4096];
        char *op = (char *)out;
        size_t ol = froom ? froom : room;
        size_t r = iconv(cd, NULL, NULL, &op, &ol);
        int e = r == (size_t)-1 ? errno : 0;
        printf(" F[");
        if (e) printf("%s ", en(e)); else printf("%zu ", r);
        hex(out, (size_t)(op - (char *)out));
        printf("]");
        if (e == E2BIG) {
            op = (char *)out;
            ol = sizeof out;
            r = iconv(cd, NULL, NULL, &op, &ol);
            printf(" F2[%s ", r == (size_t)-1 ? en(errno) : "0");
            hex(out, (size_t)(op - (char *)out));
            printf("]");
        }
        printf("\n");
        iconv_close(cd);
    }
    return 0;
}
