# P9 recovery checkpoint

This is a new continuation of issue #33, based on F8
`cb6b816923bd6f074599e7eda7afed3dea2df7d5`. The scope and fixed parents are in
[PLAN.md](PLAN.md) and [RECOVERY_F_U.md](RECOVERY_F_U.md).

## Current state before formal measurements

- Candidate production diff: 30 additions / 2 removals in `src/store.rs` only.
- Bounded one-time prefix relinquishment; no pivot/retry loop or U upgrade scheme.
- Full debug correctness: 58 ordinary tests plus 2 doctests pass; existing child
  entrances and the optional Linux diagnostic remain explicitly ignored there.
- fmt and strict Clippy pass. Release native lifetime plus kernel-witness
  diagnostic pass. F8 and reverse-release controls fail only the expected
  earlier-read-progress assertion; their native lifecycle control passes.
- 49 complete-path short normal admissions pass, with old source metadata
  clearly kept separate. Final metadata and three durable implementations passed
  another 12 short admissions. These are not performance results.
- Independent source, harness, plan arithmetic and runner reviews are in audit/.
- PLAN.json fixes 330 processes / 183,900,000 calls. No prior campaign is resumed.

Final normal ELFs are stored locally outside git at
`/workspace/scratch/8fc155a8ccb5/artifacts/bin`. The final durable rebuild narrows
no window: its worker wall timestamps enclose the CPU probes. Frozen identities
will be in `validation/FROZEN.json` before the formal runner starts.

The sole formal runner is `scripts/run_plan.py`. Each attempt has a persistent
receipt; never replay an existing ID, even if output is missing. The shared flock
is also inherited by the child, so an orphan cannot silently lose coordination.
Source/plan/ELF are rechecked after acquiring the lock. Do not replace the lock
inode, overwrite frozen source, or launch a replacement controller blindly.

Formal data, when started, goes to `results/formal/`. `scripts/summarize.py`
verifies complete outputs and exact histograms, and separately marks strict CPU
qualification. A completed process is not automatically a qualified metric.
All failures, adverse repeats and unavailable P99.9 remain visible.

No main/F branch has been modified or merged. The candidate is not adopted on
the strength of the progress diagnostic. The complete normal and durable panel
and independent numeric review are still required for an adoption decision.
