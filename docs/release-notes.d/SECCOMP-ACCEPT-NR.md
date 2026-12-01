---
section: changes
---
- **`accept()` works inside seccomp sandboxes that allow only the `accept` system call, such as dhcpcd's
  privilege-separated helper:** on x86_64 `accept()` made the `accept4` system call, which dhcpcd 10.1.0's filter does
  not allow, so the helper was killed with SIGSYS when a control command (`dhcpcd -U`, `-k`, `-n`, and so `ifdown`)
  connected to it (reported by Aqours). `accept()` now makes the `accept` system call; `accept4()` is unchanged.
