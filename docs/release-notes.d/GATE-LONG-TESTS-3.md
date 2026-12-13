---
section: changes
---
- **`getpass` reading standard input locks the stream once per line:** another thread's read of standard input no
  longer takes bytes from the middle of a password line, and a long line is read faster.
