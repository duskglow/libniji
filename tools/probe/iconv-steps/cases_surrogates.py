# cases_surrogates.py: UTF-7 and UTF-7-IMAP surrogate units (lone low, lone high, pairs) decoded into targets that
# do and do not carry surrogate code points, whole and with //IGNORE (steps.c line format: FROM TO CHUNK ROOM HEX).
rows = []
bodies = [b"3gE-", b"3gEAYQ-", b"3gE-b", b"2D0-", b"2D0AYQ-", b"2D3eAQ-", b"3gHeAQ-", b"3gHcAQ-", b"2D0", b"3gE",
          b"AGHeAQ-", b"2D3cAdgA-"]
targets = ["UCS-4BE", "UCS-4LE", "UTF-32BE", "WCHAR_T", "UTF-16BE", "UCS-2", "UTF-8", "ISO-2022-JP", "UTF-7",
           "UTF-7-IMAP", "ISO-8859-1"]
for frm, shift in (("UTF-7", b"+"), ("UTF-7-IMAP", b"&")):
    for body in bodies:
        for to in targets:
            for suffix in ("", "//IGNORE"):
                data = b"a" + shift + body
                rows.append("%s %s%s 0 0 %s" % (frm, to, suffix, data.hex().upper()))
                rows.append("%s %s%s 1 0 %s" % (frm, to, suffix, data.hex().upper()))
print("\n".join(rows))
