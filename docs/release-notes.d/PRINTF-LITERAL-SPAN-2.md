---
section: changes
---
- **Literal text in a `printf` format costs about a tenth of the instructions it did:** the `printf` family skips each
  run of literal text with one vector search for the next `%` instead of reading it a byte at a time. `snprintf`
  with `"%d"` followed by 4000 bytes of text now takes about 2,600 instructions per call (about 0.5 per text byte),
  against about 24,800 before. Output, return values and `%n` positions are unchanged. A format with no literal text
  (`"%d"` alone) takes about 27 more instructions per call than before (412 against 385).
