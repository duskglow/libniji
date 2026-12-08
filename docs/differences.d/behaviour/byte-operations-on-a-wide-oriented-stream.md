---
order: 200
---
area: Byte operations on a wide-oriented stream
libniji: `fgetc`, `fread`, `fgets`, `getdelim`, `ungetc` and `fputc` work on the stream's bytes in order: the next byte is the one after the last wide character delivered, read from the file when the buffer has none, with the indicators of a byte read; a byte written lands after the wide output before it. At end of input inside a character, the wide read is `EILSEQ` with the bytes consumed when the character's first byte began the buffer's latest fill, and otherwise `WEOF` with the bytes back for the byte reads.
glibc: Returns the same bytes while its wide layer has not converted them yet (after an invalid sequence, the bytes from its first one; after an incomplete character at end of input that follows other input in its buffer, its bytes); once it has converted ahead, a byte read returns `EOF` and sets neither indicator, and a byte written goes ahead of wide output not yet flushed. For an incomplete character at end of input that straddles or follows a buffer boundary, whether the read is `EILSEQ` with its bytes consumed depends on how far its wide layer has converted ahead.
decision: D-12.27, D-12.28, D-12.29 (ISO C leaves mixing undefined); compat flag COMPAT-44 (registered, not implemented). The reference's result in these cases depends on how far its wide layer has converted ahead (its buffer sizes), which no program can rely on, and an `EOF` with no indicator set is never a correct end of input.
clauses: `s12_8_c_6`, `s12_1_c_4`, `s12_10_c_0`, `conformance/c/s12_wide_byte_reads.c`
