---
section: changes
---
- **Literal text in a `printf` format costs about an eighth of the instructions it did:** the `printf` family skips
  each run of literal text with one vector search for the next `%` instead of reading it a byte at a time. `snprintf`
  with `"%d"` followed by 4000 bytes of text now takes about 2,600 instructions per call (about 0.55 per text byte),
  against about 20,800 before. Output, return values and `%n` positions are unchanged. A format of 16 bytes or more
  with literal text takes fewer instructions than before (a 26-byte one with one `%d`: 611 against 641); a shorter
  one takes up to 8 more (`"%d"` alone 410 against 402).
