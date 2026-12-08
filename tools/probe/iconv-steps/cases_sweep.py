# cases_sweep.py: sweep cases for the iconv probe (steps.c line format: FROM TO CHUNK ROOM HEX).
# Every JIS X 0208 cell (by row, //IGNORE so unassigned cells skip), every BMP code point and a
# stride of the astral planes into ISO-2022-JP, UTF-7 and UTF-7-IMAP (//IGNORE), the encoders'
# output decoded back, and seeded random byte strings for the decoders.
import random

out = []
for esc in ("1B2442", "1B2440"):
    for r in range(0x21, 0x7F):
        body = "".join("%02X%02X" % (r, c) for c in range(0x21, 0x7F))
        out.append("ISO-2022-JP UTF-8//IGNORE 0 0 %s%s1B2842" % (esc, body))


def utf8(cps):
    return "".join(chr(c).encode("utf-8", "surrogatepass").hex().upper() for c in cps)


blocks = [list(range(b, b + 256)) for b in range(0, 0x10000, 256)]
blocks = [[c for c in blk if not 0xD800 <= c < 0xE000] for blk in blocks]
blocks = [b for b in blocks if b]
blocks.append(list(range(0x10000, 0x110000, 0x1111)))
for to in ("ISO-2022-JP//IGNORE", "UTF-7", "UTF-7-IMAP"):
    for blk in blocks:
        out.append("UTF-8 %s 0 0 %s" % (to, utf8(blk)))

rng = random.Random(20261208)
alpha = list(range(0x20, 0x7F)) + [0x1B, 0x2B, 0x2D, 0x26, 0x0A, 0x80, 0xFF, 0x24, 0x28, 0x42, 0x4A, 0x40]
for frm in ("ISO-2022-JP", "UTF-7", "UTF-7-IMAP"):
    for i in range(300):
        n = rng.randint(1, 24)
        if frm == "ISO-2022-JP":
            parts = []
            while len(parts) < n:
                pick = rng.random()
                if pick < 0.2:
                    parts += [0x1B, 0x24, rng.choice([0x42, 0x40])]
                elif pick < 0.3:
                    parts += [0x1B, 0x28, rng.choice([0x42, 0x4A])]
                else:
                    parts.append(rng.choice(alpha))
            data = parts
        else:
            shift = 0x2B if frm == "UTF-7" else 0x26
            b64 = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/,"
            data = []
            while len(data) < n:
                pick = rng.random()
                if pick < 0.25:
                    data.append(shift)
                elif pick < 0.75:
                    data.append(rng.choice(b64))
                else:
                    data.append(rng.choice(alpha))
        hx = "".join("%02X" % b for b in data)
        suffix = rng.choice(["", "//IGNORE"])
        chunk = rng.choice([0, 0, 1, 2, 3])
        room = rng.choice([0, 0, 0, 1, 2, 3, 5])
        out.append("%s UTF-8%s %d %d %s" % (frm, suffix, chunk, room, hx))
print("\n".join(out))
