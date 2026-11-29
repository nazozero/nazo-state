# Native formal campaign: recovery and evidence

**Status: complete. Do not rerun the completed campaign or invoke its one-off
resume controller again.** The retained scope is **135 complete observations
plus one preserved ENOSPC-truncated observation**, not an error-free campaign.
This note records existing evidence; creating it did not build or run anything.

## Exact measured identity

- Measured ELF: `/tmp/nazo42-r8-native-target/release/nazo-round8-native`.
- ELF SHA-256:
  `3d71f4edf0541d5d1a3c071d55894af775bc6455fc7dac7852b77a46db267160`.
- Recorded source head: `b5ef6e8db9dd6e26e99fada09f953e92ec076ec0`.
  The exact per-file map in [build-receipt.json](../results/native/build-receipt.json)
  is authoritative; a head name alone does not describe a potentially dirty build.
- Harness `src/main.rs` SHA-256:
  `1d1cae829760ddbeed2f64845b15d5f96352502df0e5e64fd863d02096c5bd80`.
- Candidate `src/store.rs` SHA-256:
  `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae`.

Baseline `306d40af…`, exact F7 `ac8f724…` and candidate are linked into this
same Rust 1.100.0 release / thin-LTO ELF. Each observation used one caller on
guest CPU 0 and the same deterministic native hasher. The fixed
[manifest](../results/native/manifest.json) contains three shuffled repeats:
108 native observations (six workloads × two passes × three controls × three
repeats) and 27 lifecycle observations (three value shapes × three controls ×
three repeats). These are separate from the external-engine campaign.

## Interruption and completed recovery

The first runner retained observations 1–46. Workspace ENOSPC truncated the
stdout record for observation 47. The one-off [resume.py](resume.py) preserved
the entire interrupted stream, checked the original source map and ELF, kept
all 46 complete records, repeated the incomplete observation 47, and then
executed the previously unfinished observations 48–135. **Zero complete
observations were replayed; there was no retry chosen by speed.**

- Final complete stream: [runs.jsonl.gz](../results/native/runs.jsonl.gz).
  SHA-256 of its uncompressed JSONL bytes:
  `353c1239d179a501091221161ca43568beeec5f2ded3545cb8e71790fa7f2053`.
- Original interrupted stream:
  [interrupted-prefix.jsonl.gz](../results/native/interrupted-prefix.jsonl.gz).
  SHA-256 of its uncompressed bytes:
  `9dd9e8bfac2e9ee9c49f112b10070fb2dc65fdd7dff014b6f903cbf16606a1e9`.
- [Completion receipt](../results/native/receipt.json) binds both streams,
  original inputs, exact ELF and resume-controller SHA-256. Its
  `all_children_successful` field describes the 135 final complete rows and
  does not erase the environmental failure.

## Review and recovery entry points

[NATIVE_REVIEW.md](../audit/NATIVE_REVIEW.md) explains timed boundaries,
ownership/oracle coverage, the interrupted-prefix checks and the shared-host
limits. [NATIVE_NUMERIC_REVIEW.json](../audit/NATIVE_NUMERIC_REVIEW.json) and
[NATIVE_RESULTS.md](../audit/NATIVE_RESULTS.md) preserve the independent offline
reconstruction, all repeat ranges, paired ratios and unfavorable observations:
77,760,000 timed native operations, 54 exact histograms / 5,400,000 latency
samples, 442,368 created/destroyed objects and 110,592 replacement transactions.
All 24 VmHWM inconsistencies remain in the evidence.

To recover the study, inspect these receipts and retained results first. Any
restored executable must match the measured ELF hash above. A fresh build is a
new executable identity and must not be assigned the old measurements. Neither
the allocation reductions nor the completed recovery imply default adoption;
the recorded ordinary-path, tail-latency and large-inline-value regressions
remain part of the decision.
