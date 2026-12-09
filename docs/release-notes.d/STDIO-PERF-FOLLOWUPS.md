---
section: changes
---
- **`fopen` and `fclose` use no atomic instructions in a single-threaded process:** while the process has one
  thread, they take the stream-list and stream locks with plain loads and stores. Once a thread is created, they
  go back to atomic instructions for good (D-12.35).
