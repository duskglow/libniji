---
section: changes
---
- **`open_memstream` and `open_wmemstream` positions keep the data (D-12.14):** after `rewind`, `fseek(f, 0,
  SEEK_END)` goes to the end of what was written instead of 0 (and a write there appends instead of replacing it);
  a seek past the data extends it with zeros at once, or fails with `ENOMEM`, as the reference library does.
  `__freadable` answers 1 on these streams, `__freading` 1 on `open_memstream` and 0 on `open_wmemstream`, and
  `__fwriting` 0, in every state.
