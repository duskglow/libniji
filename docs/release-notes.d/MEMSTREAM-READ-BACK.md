---
section: changes
---
- **`open_memstream` and `open_wmemstream` streams read back what was written (D-12.14):** after `rewind`, `fseek`
  or `fsetpos`, `fread`, `fgetc`, `fgets`, `getline` and `fgetwc` return the data written instead of nothing, as
  scipy's `MessageStream` expects, and `*ptr` and `*size` are set at `fflush` and `fclose` only, not at a seek.
