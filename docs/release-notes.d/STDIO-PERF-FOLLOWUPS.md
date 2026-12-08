---
section: changes
---
- **Grouped and locale-digit numbers in `printf` need no memory:** the `'` and `I` flags now rebuild a number's
  text as it is formatted, so `%'f`, `%If` and `%'d` of any length no longer allocate (before, a text past 128 bytes
  did). The output is unchanged. In a single-threaded process `fopen` and `fclose` take the stream-list and stream
  locks without atomic instructions (D-12.35).
