---
section: changes
---
- **The loader cache written by `ldconfig` is sealed under fs-verity where the file system has it:** a sealed cache
  cannot be rewritten in place (replace it by rename). Sealing never fails a write: where it is refused the file is
  installed unsealed. `locale-archive` and the other files `localedef` writes are not sealed. A temporary file left
  by a run that died is removed before the next write.
