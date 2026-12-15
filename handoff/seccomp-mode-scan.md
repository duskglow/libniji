# SECCOMP-MODE-SCAN handoff
Branch task/seccomp-mode-scan, head d527aee9f (= task/trust-mseal-4-scan, origin/next already in it; no new code).
Gate (shiki:seccomp-mode-scan-gate) rc 0. Plants (shiki:seccomp-mode-scan-plants, handoff/TRUST-MSEAL-4-plants.txt): 3 CAUGHT, 1 CAUGHT by timeout (scan-newline-kept hangs the test, 600 s), 0 survived.
Informational: the timeout-caught plant costs ~15 min; a bounded message would be faster.
Next step: land.
