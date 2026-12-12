---
section: changes
---
- **Files written by `ldconfig`, `localedef` and `locale-gen` are sealed under fs-verity where the file system has
  it:** a sealed file cannot be rewritten in place (replace it by rename). Sealing never fails a write: where it is
  refused the file is installed unsealed.
