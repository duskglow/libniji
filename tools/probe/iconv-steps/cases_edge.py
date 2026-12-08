# cases_edge.py: hand-picked edge cases for the iconv step probe (steps.c line format: FROM TO CHUNK ROOM HEX):
# every escape and shift form, split escapes, unterminated shifts, "+-", surrogate pairs, //IGNORE, //TRANSLIT.
import sys
E = b"\x1b"
def h(b):
    return b.hex().upper() if b else "-"
def u(s):
    return s.encode("utf-8")
rows = []
def c(fr, to, data, chunk=0, room=0):
    rows.append(f"{fr} {to} {chunk} {room} {h(data)}")
J = "ISO-2022-JP"
# decode ISO-2022-JP
dec = [
    b"abc", E+b"$B0!"+E+b"(Ba", E+b"$@0!", E+b"(J\\~", E+b"(I1", E+b"$A0!", E+b"$(D0!", E+b"$(B0!",
    E+b"$B0!", b"a"+E+b"$", b"a"+E, b"a"+E+b"$B0", b"\x80", E+b"$B\x80\x80", E+b"$B\n", E+b"$B0!\n0!",
    E+b"$B\"/", E+b"$B!!", E+b"$B~~", E+b"$B\x21\x7f", b"\x0e1\x0f", E+b"x", E+b"(B"+E+b"(B", E+b"$B"+E+b"$B0!",
    E+b"(J\x80", E+b"(J\x5c\x7e\x7f", E+b"$B0", E+b"$Bt$", E+b"$Bt'", E+b"$B-!", E+b"$By!", E+b"$B!A", E+b"$B\"L",
    E+b"$B\x20\x21", E+b"$B!\x20", E+b"$B\x1b(B", E+b"$B0"+E+b"(B", b"\r\n", E+b"(J\r\n"+E+b"$B\r\n", E+b"N", E+b"(", E+b"$(",
    E+b"$Bt&", E+b"$B\x7f\x21", E+b"$B\x21\x21\x00",
]
for d in dec:
    c(J, "UTF-8", d)
for d in [E+b"$B0!"+E+b"(Ba", b"a"+E+b"$B0!0!"+E+b"(J\\", E+b"$B0!", E+b"$B0", b"a\x80b", E+b"$B\"/0!", E+b"$B0"+E+b"(Bb"]:
    for ch in (1, 2, 3):
        c(J, "UTF-8", d, ch)
for d in [b"a\x80b", E+b"$B\"/0!", E+b"$B\x80!0!", E+b"x0", E+b"(I1a", E+b"$B0\n0!", E+b"$B0"]:
    c(J, "UTF-8//IGNORE", d)
c(J, "UTF-16LE", E+b"$B0!"+E+b"(B")
c("CSISO2022JP", "UTF-8", E+b"$B0!")
c("ISO2022JP", "UTF-8", E+b"$B0!")
# encode ISO-2022-JP
enc = ["abc", "aあb", "あ", "あ\n", "あa", "¥", "¥a", "‾", "¥あ", "ｱ", "é", "〜", "～", "‖", "∥", "−", "－", "¢",
       "￠", "¬", "￢", "a\u0000b", "あ\x00", "\x1b", "\x0e", "\x80", "€", "😀", "①", "　", "\\", "~", "¥\\", "¥~", "\r\n", "あ\r", "あ\x1b"]
for s in enc:
    c("UTF-8", J, u(s))
for s in ["é", "ｱ", "€", "😀", "aéb", "あéい", "¥é", "①"]:
    c("UTF-8", J + "//TRANSLIT", u(s))
    c("UTF-8", J + "//IGNORE", u(s))
for s in ["aあb", "あい", "¥a"]:
    for room in (1, 2, 3, 4, 5):
        c("UTF-8", J, u(s), 0, room)
c("UTF-8", J, u("あ"), 0, 3)
c("UTF-8", J, u("あ"), 1)
c("UTF-16LE", J, "aあ".encode("utf-16le"))
# UTF-7 decode
U = "UTF-7"
for d in [b"Hi Mom -+Jjo--!", b"+ZeVnLIqe-", b"A+ImIDkQ.", b"+-", b"+", b"a+", b"+AGE", b"+AGEA", b"+AGEB", b"+AGE-", b"+AGEAYQ-", b"+AGEAYQ", b"+AGEAYg-",
          b"+2D3eAQ-", b"+2D0-", b"+3gE-", b"+2D0AYQ-", b"~\\", b"!\"#$%&*;<=>@[]^_`{|}", b"\x80", b"a\x00b", b"+AGE a", b"+AGE.", b"+AGE+-",
          b"+A-", b"+AG-", b"+AGE", b"+AAA-", b"+/v8-", b"+/v//w-", b"+Jjo", b"+Jjo-", b"+JjoAYQBi-", b"+JjoAYQBiAGM-", b"+Jjo\x80", b"\t\r\n ", b"+\x80",
          b"+++", b"+-+-", b"+AGEAYQBhAGE-", b"+2D3eAdg93gE-", b"+2D3Y-", b"+2D3YPd4B-", b"+/9/-", b"+/9//w-", b"+AAAAAA-", b"+ImI-a", b"+ImIA-", b"+ImIAAA-", b"+ImIAAAA-"]:
    c(U, "UTF-8", d)
for d in [b"Hi Mom -+Jjo--!", b"+2D3eAQ-", b"+-a", b"+ZeVnLIqe-", b"+AGEAYQ"]:
    for ch in (1, 2, 3):
        c(U, "UTF-8", d, ch)
for d in [b"+AGEB", b"a\x80b", b"+2D0-x", b"+3gE-x", b"+Jjo\x80a"]:
    c(U, "UTF-8//IGNORE", d)
c("UTF7", "UTF-8", b"+Jjo-")
# UTF-7 encode
for s in ["Hi Mom -☺-!", "+", "a+b", "日本語", "A≢Α.", "!\"#$%&*;<=>@[]^_`{|}", "~", "\\", "😀", "a😀b", "☺a", "☺-", "☺ ", "☺.", "☺\n", "\x00", "\x80", "\x01",
          "\t\r\n ", "☺☺", "☺☺☺", "é", "éa", "é1", "éA", "é/", "é+", "a'(),-./:?", "﻿", "\U0010ffff", "\x7f", "\x1b", "ééé", "€"]:
    c("UTF-8", U, u(s))
for s in ["Hi Mom -☺-!", "😀", "a+"]:
    for room in (1, 2, 3, 4, 5, 6):
        c("UTF-8", U, u(s), 0, room)
c("UTF-8", U, u("☺"), 1)
c("UTF-8", U, u("éa"), 1)
c("UTF-8", U + "//IGNORE", b"a\xffb")
c("UTF-8", U + "//TRANSLIT", u("a☺b"))
# IMAP
for s in ["&", "a&b", "日本語", "~peter/mail/台北/日本語", "+", "é", "\x7f", "\x80", "😀", "\x01", "a b"]:
    c("UTF-8", "UTF-7-IMAP", u(s))
for d in [b"&-", b"&ZeVnLIqe-", b"&ZeVnLIqe", b"+-", b"&Jjo-", b"&2D3eAQ-", b"~peter/mail/&U,BTFw-/&ZeVnLIqe-", b"&AGE-", b"&AGEA-", b"&U,BTFw-", b"&U/BTFw-", b"\x7f", b"&-&-", b"&", b"&AGE", b"&-a", b"&AGEAYQ-"]:
    c("UTF-7-IMAP", "UTF-8", d)
sys.stdout.write("\n".join(rows) + "\n")
