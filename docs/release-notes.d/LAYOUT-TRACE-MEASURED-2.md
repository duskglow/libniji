---
section: changes
---
- **Start-up layout covers what short programs run (D-X.1005):** libc.so.6's start-up text now also groups the exit
  path of a dynamically linked program and the text that shell-like starts run (`getopt_long`, stdio `fopen`/`fileno`,
  `statfs`, heap growth). On a Haswell-EP host, a dynamic program that only starts and exits faults in 3
  executable 64 KiB windows of libc.so.6 instead of 7, and `bash --version` in 14 instead of 21 (`ls` and `sed` 23
  instead of 24-25). Growing cold code elsewhere in the library no longer moves the start-up page counts.
