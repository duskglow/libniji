# LAYOUT-JITTER-JUDGE: start-up rows judge own windows apart from layout windows

Kind: code. Size: M. Plan: docs/plans/LAYOUT-JITTER.md design D. Premise: an unrelated change re-rolls where untraced
text lands (HEAP-PARK-RELEASE-3: 47 -> 48 on base 08de4d432, 46 -> 46 on next 73f10066a, same change).

1. Extend `tools/hottext/faultmap.py` to dynamic programs (mmap events, faults after the probe exec, function per fault).
2. A classifier: a window the head faults and the base does not is *own* if it holds a function whose bytes or callees
   the diff changed, else *layout*. Base products from the train cache of next, else built on the same host.
3. On a start-up exact-row red, the test prints the classification; only own windows stay red under the amended #4347.
4. Done: this plan's A/B maps give 0 own / 0 layout; HEAP-PARK-RELEASE-3 old base/head give 0 own / 1 layout. Plants:
   misclassify an own window as layout; drop the exec reset.
