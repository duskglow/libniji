# back.py STOCK_OUTPUT: round-trip cases for the iconv step probe. For every whole-buffer encoder
# line of the reference's output (FROM UTF-8, TO ISO-2022-JP, UTF-7 or UTF-7-IMAP, any //suffix,
# one call), print a case that decodes the bytes the reference wrote (calls and flush) back to
# UTF-8, whole and one byte at a time.
import re
import sys

ENC = {"ISO-2022-JP", "UTF-7", "UTF-7-IMAP"}
for line in open(sys.argv[1]):
    head, _, calls = line.partition(" => ")
    f = head.split()
    if len(f) < 5 or f[0] != "UTF-8" or f[2] != "0":
        continue
    to = f[1].split("//")[0]
    if to not in ENC:
        continue
    out = "".join(m.group(1) for m in re.finditer(r"\[\S+ \S+ ([0-9A-F]*) ?\]", calls))
    out += "".join(re.findall(r"F\[\S+ ([0-9A-F]*)\]", calls))
    if out:
        print("%s UTF-8 0 0 %s" % (to, out))
        print("%s UTF-8 1 0 %s" % (to, out))
