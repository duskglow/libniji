/* The whole code space of each charset named on the command line, as iconv converts it, built
 * once against the reference C library and once against libniji (crates/products/tests/runtime/iconv_codespace_products.rs
 * compares the two outputs line by line). Per charset:
 *   D <seq> <cp>...   a complete sequence and the code points it decodes to (pivot UCS-4LE)
 *   I <seq> <used>    EILSEQ for this sequence; <used> is the input consumed before it
 *   T/P <seq>         a sequence still incomplete at 4 bytes / any other outcome
 *   G <seq> <cp>... r=<ret> e=<errno> left=<n>   the same invalid sequence and "A" with //IGNORE
 *   E <cp> <seq>      the encoding of a code point (U+0000..U+10FFFF, no surrogates)
 *   BT/BI <block> <hash>  per 256 code points: a hash of each code point's encoding with
 *                     //TRANSLIT (BT) and with //IGNORE (BI): output, return value, errno, input left
 * Sequences grow a byte at a time while iconv reports EINVAL, up to 4 bytes. After the argument
 * -c, the D/I/T/P/G lines of sequences longer than two bytes are not written but hashed, one line
 * per two-byte prefix (GB18030's four-byte area alone would be 165 million lines):
 *   H <prefix> <lines> <hash>
 * -c applies to the charsets named after it. After -s i/K (NEXTEST-TAIL-SHARD), only part i of K: the sequences
 * whose first byte b has b % K == i and the blocks k with k % K == i (the K parts are disjoint and cover the code
 * space); it too applies to the charsets named after it. */
#include <errno.h>
#include <iconv.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>

static iconv_t dec, dec_ign, enc, enc_tr, enc_ign;

static unsigned long long fnv(unsigned long long h, const void *p, size_t n);

/* Lines of sequences longer than two bytes fold into fold_hash (compact mode). */
static int compact, folding;
/* -s i/K: this run is part `part` of `parts`. */
static unsigned int part, parts = 1;
static unsigned long long fold_hash, fold_lines;

static void out(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    if (folding) {
        char buf[256];
        int n = vsnprintf(buf, sizeof buf, fmt, ap);
        if (n > 0) fold_hash = fnv(fold_hash, buf, (size_t)n < sizeof buf ? (size_t)n : sizeof buf - 1);
        if (strchr(buf, '\n')) fold_lines++;
    } else {
        vprintf(fmt, ap);
    }
    va_end(ap);
}

static void hex(const unsigned char *s, size_t n) {
    for (size_t i = 0; i < n; i++) out("%02X", s[i]);
}

static void ignored(const unsigned char *seq, size_t n) {
    unsigned char in[8];
    unsigned int buf[16];
    memcpy(in, seq, n);
    in[n] = 'A';
    char *ip = (char *)in, *op = (char *)buf;
    size_t il = n + 1, ol = sizeof buf;
    iconv(dec_ign, NULL, NULL, NULL, NULL);
    errno = 0;
    size_t r = iconv(dec_ign, &ip, &il, &op, &ol);
    int e = r == (size_t)-1 ? errno : 0;
    out("G ");
    hex(seq, n);
    for (unsigned int *p = buf; (char *)p < op; p++) out(" %X", *p);
    out(" r=%ld e=%d left=%zu\n", (long)r, e, il);
}

static void walk(unsigned char *seq, size_t n) {
    for (int b = 0; b < 256; b++) {
        if (n == 1 && (unsigned int)b % parts != part) continue;
        seq[n - 1] = (unsigned char)b;
        unsigned int buf[8];
        char *ip = (char *)seq, *op = (char *)buf;
        size_t il = n, ol = sizeof buf;
        iconv(dec, NULL, NULL, NULL, NULL);
        size_t r = iconv(dec, &ip, &il, &op, &ol);
        if (r != (size_t)-1 && il == 0) {
            out("D ");
            hex(seq, n);
            for (unsigned int *p = buf; (char *)p < op; p++) out(" %X", *p);
            out("\n");
        } else if (r == (size_t)-1 && errno == EINVAL) {
            if (n == 2 && compact) {
                folding = 1;
                fold_hash = 14695981039346656037ULL;
                fold_lines = 0;
                walk(seq, 3);
                folding = 0;
                printf("H %02X%02X %llu %016llX\n", seq[0], seq[1], fold_lines, fold_hash);
            } else if (n < 4) walk(seq, n + 1);
            else { out("T "); hex(seq, n); out("\n"); }
        } else if (r == (size_t)-1 && errno == EILSEQ) {
            out("I "); hex(seq, n); out(" %zu\n", n - il);
            ignored(seq, n);
        } else {
            out("P "); hex(seq, n); out(" %zu\n", n - il);
        }
    }
}

static unsigned long long fnv(unsigned long long h, const void *p, size_t n) {
    const unsigned char *s = p;
    for (size_t i = 0; i < n; i++) h = (h ^ s[i]) * 1099511628211ULL;
    return h;
}

/* Encode c with cd; fold the outcome into h. Returns whether it succeeded. */
static int encode(iconv_t cd, unsigned int c, unsigned char *out, size_t *len, unsigned long long *h) {
    char *ip = (char *)&c, *op = (char *)out;
    size_t il = 4, ol = 64;
    iconv(cd, NULL, NULL, NULL, NULL);
    errno = 0;
    size_t r = iconv(cd, &ip, &il, &op, &ol);
    int e = r == (size_t)-1 ? errno : 0;
    if (r != (size_t)-1) iconv(cd, NULL, NULL, &op, &ol);
    *len = (size_t)(op - (char *)out);
    if (h) {
        long rr = (long)r;
        *h = fnv(*h, out, *len);
        *h = fnv(*h, &rr, sizeof rr);
        *h = fnv(*h, &e, sizeof e);
        *h = fnv(*h, &il, sizeof il);
    }
    return r != (size_t)-1;
}

int main(int argc, char **argv) {
    for (int a = 1; a < argc; a++) {
        const char *cs = argv[a];
        if (strcmp(cs, "-c") == 0) {
            compact = 1;
            continue;
        }
        if (strcmp(cs, "-s") == 0) {
            if (a + 1 >= argc || sscanf(argv[++a], "%u/%u", &part, &parts) != 2 || parts == 0 || part >= parts) {
                fprintf(stderr, "-s wants i/K with i < K\n");
                return 2;
            }
            continue;
        }
        char tr[96], ig[96];
        snprintf(tr, sizeof tr, "%s//TRANSLIT", cs);
        snprintf(ig, sizeof ig, "%s//IGNORE", cs);
        dec = iconv_open("UCS-4LE", cs);
        dec_ign = iconv_open("UCS-4LE//IGNORE", cs);
        enc = iconv_open(cs, "UCS-4LE");
        enc_tr = iconv_open(tr, "UCS-4LE");
        enc_ign = iconv_open(ig, "UCS-4LE");
        if (dec == (iconv_t)-1 || dec_ign == (iconv_t)-1 || enc == (iconv_t)-1 || enc_tr == (iconv_t)-1 || enc_ign == (iconv_t)-1) {
            printf("charset %s: cannot open\n", cs);
            continue;
        }
        printf("charset %s\n", cs);
        unsigned char seq[4];
        walk(seq, 1);
        for (unsigned int block = 0; block < 0x1100; block++) {
            if (block % parts != part) continue;
            unsigned long long h = 14695981039346656037ULL, hi = h;
            for (unsigned int c = block << 8; c < (block + 1) << 8; c++) {
                if (c >= 0xD800 && c < 0xE000) continue;
                unsigned char out[64];
                size_t n;
                if (encode(enc, c, out, &n, NULL)) {
                    printf("E %X ", c);
                    hex(out, n);
                    printf("\n");
                }
                encode(enc_tr, c, out, &n, &h);
                encode(enc_ign, c, out, &n, &hi);
            }
            printf("BT %X %016llX\nBI %X %016llX\n", block, h, block, hi);
        }
        iconv_close(dec);
        iconv_close(dec_ign);
        iconv_close(enc);
        iconv_close(enc_tr);
        iconv_close(enc_ign);
    }
    return 0;
}
