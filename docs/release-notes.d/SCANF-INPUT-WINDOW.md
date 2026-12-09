---
section: changes
---
- **scanf (D-12.37):** scanf reads its input a window at a time instead of one character per call: `fscanf` takes
  fields straight from the stream's buffer, `sscanf` no longer measures its whole string first, and integer and
  floating fields are parsed in place. `fscanf("%d")` and `sscanf("%lf")` take about 60% and 50% fewer
  instructions; behaviour is unchanged.
