# cases_bytes.py: every byte alone and after each prefix in each decoder, chunked and small-room variants,
# and //TRANSLIT staging cases for the iconv step probe (steps.c line format).
import sys
E = b"\x1b"
rows = []
def h(b):
    return b.hex().upper() if b else "-"
def c(fr, to, data, chunk=0, room=0, froom=0):
    rows.append(f"{fr} {to} {chunk} {room} {h(data)}" + (f" {froom}" if froom else ""))
u = lambda s: s.encode("utf-8")
J, U, I = "ISO-2022-JP", "UTF-7", "UTF-7-IMAP"
# every single byte, alone and after a prefix, in each decoder
for b in range(256):
    c(U, "UTF-8", bytes([b]))
    c(I, "UTF-8", bytes([b]))
    c(U, "UTF-8", b"+AGE" + bytes([b]))
    c(I, "UTF-8", b"&AGE" + bytes([b]))
    c(U, "UTF-8", b"+" + bytes([b]))
    c(I, "UTF-8", b"&" + bytes([b]))
    c(J, "UTF-8", bytes([b]))
    c(J, "UTF-8", E + b"$B" + bytes([b]))
    c(J, "UTF-8", E + b"(J" + bytes([b]))
    c(J, "UTF-8", E + bytes([b]) + b"a")
# every ASCII char encoded, alone and after a base64 char, and after JIS modes
for b in range(128):
    ch = bytes([b])
    c("UTF-8", U, ch)
    c("UTF-8", I, ch)
    c("UTF-8", U, u("é") + ch)
    c("UTF-8", I, u("é") + ch)
    c("UTF-8", J, u("あ") + ch)
    c("UTF-8", J, u("¥") + ch)
for d in [b"a+3gE-", b"+AGE-+3gE-", b"+AGE-x+3gE-", b"+AGE+3gE-", b"+AGF-", b"+AGF", b"+AGFa-", b"+2D0", b"+/9/", b"+2D0AYQ", b"+ a", b"+.", b"+AGE-+2D0-",
          b"+2D3eAQ", b"a+2D3-", b"+AGEA", b"+AGEB-", b"+3gEAYQ-", b"+3gHYPQ-", b"+2D3YPd4B-", b"+2D3YPdg93gE-", b"+2D3YPQBh-", b"ab+2D0AYQ-"]:
    c(U, "UTF-8", d)
    c(U, "UTF-8//IGNORE", d)
for d in [b"+2D0AYQ-", b"+3gE-", b"+2D3Y-", b"+ImIA-", b"a+3gE-"]:
    for ch in (1, 2, 3, 4):
        c(U, "UTF-8", d, ch)
for d in [b"&AGE a", b"&AGEa", b"&AGE.", b"&3gE-", b"&2D0-", b"&2D3eAQ-", b"&AGF-", b"\t\r\n", b"&ImIA-"]:
    c(I, "UTF-8", d)
    c(I, "UTF-8//IGNORE", d)
# flush room
for s, fr in [("☺", 1), ("é", 1), ("日本語", 1)]:
    c("UTF-8", U, u(s), 0, 3, fr)
for s in ["あ", "¥"]:
    c("UTF-8", J, u(s), 0, 5, 2)
c("UTF-8", J, u("¥"), 0, 4, 2)
# encode extras
for s in ["\U000e0001", "a\U000e0001b", "あ\U000e0001", "�", "§", "―", "—", "¶"]:
    c("UTF-8", J, u(s))
c("UCS-4BE", U, bytes.fromhex("00110000"))
c("UCS-4BE", J, bytes.fromhex("00110000"))
c("UCS-4BE", U, bytes.fromhex("0000D800"))
for s in ["é", "😀", "☺☺"]:
    c("UTF-8", I, u(s), 0, 3)
c(J, U, E + b"$B0!" + E + b"(B")
c(U, J, b"+MCE-a")
c(J, J, E + b"$B0!")
c(U, U, b"+MCE")
c(J, "ISO-2022-JP//TRANSLIT", E + b"$B0!")
for s in ["あ€", "あé", "¥€", "€"]:
    c("UTF-8", J + "//TRANSLIT", u(s))
    c("UTF-8", J + "//TRANSLIT", u(s), 0, 4)
sys.stdout.write("\n".join(rows) + "\n")
