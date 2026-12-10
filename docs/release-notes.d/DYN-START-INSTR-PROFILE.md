- Dynamic start-up: the loader hashes each relocation's symbol name eight bytes at a time; every dynamically
  linked program starts with 2-3.6% fewer user instructions (gzip, printf, bash, ls, gawk `--version`).
