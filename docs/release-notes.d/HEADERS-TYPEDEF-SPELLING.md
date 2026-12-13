---
section: changes
---
- **Typedef names in declarations (D-X.272):** the installed headers now declare functions with the typedef names
  programs see with the reference (`void *malloc (size_t)`, `ssize_t read (int, void *, size_t)`, `__pid_t getpid
  (void)`, `time_t time (time_t *)`), so bindgen maps `size_t` and `ssize_t` parameters to `usize` and `isize` (mesa's
  rusticl builds). The types themselves are unchanged.
