---
section: changes
---
- **zic and zdump:** `zic -t` with an absolute path makes the link at that path (it was made below `-d`); `zdump`
  warns about an abbreviation over six characters or with characters other than ASCII letters, digits, `-` and `+`,
  as well as one under three (an empty one is not checked), once per run (once per zone with `-v`).
