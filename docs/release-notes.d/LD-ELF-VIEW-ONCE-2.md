---
section: changes
---
- **Faster dynamic start-up and `dlopen`:** the dynamic loader now reads each object's dynamic array and
  program headers once, noting where every entry it needs lies, instead of walking them again for each
  value. A dynamically linked empty program starts in about 4% fewer instructions, `ls --version` in about
  5% fewer and `dlopen` of 52 libraries in about 4.5% fewer, with no added page faults (D-27.114).
