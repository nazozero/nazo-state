# Retained evidence from existing CI CPU profile run 46284186946

The parent [CI_PROFILE_REVIEW.md](../CI_PROFILE_REVIEW.md) explains the findings
and attribution limits. This directory preserves approximately 385 KB of text
evidence from the existing CI artifact; it is separate from local round-8 timing
and diagnostic results. The complete 254,600-byte original download is also
retained as [original-artifact.zip](original-artifact.zip), SHA-256
`bc432035ac0f4b3dc002e3e4e7082e0ce32721b743fc44b674a566b3315a196b`.

## Retention

- `environment.txt`, `commands.txt`, `build.txt`, `binary-notes.txt`, `status.json`:
  original top-level receipts.
- Each of the six case directories: complete small `report.txt`, selected
  successful-attempt status/commands/benchmark JSON and stderr; original
  `selected-attempt.txt`; failed ordinary-user attempt status and recording error.
  Successful files are flattened from the selected `sudo` subdirectory. Original
  CI paths remain unchanged inside the copied text.
- `source-binding.json`: immutable GitHub merge tree, workflow run identity,
  independently checked source blobs/SHA-256 values, two pinned upstream Kevy
  source identities, and the rechecked ZIP digest.
- `derived-summary.json`: exclusive report rows, separately labeled raw-count
  call-chain groups, clock/heap caller contexts, and the churn live-return formula.
  Inclusive groups overlap. Raw count percentages are not the period-weighted
  report overhead column and neither is throughput, wall time or cache traffic.
- `selected-stacks.txt`: a few verbatim original sample stacks with their original
  1-based sample ordinals. Selection is purposeful, not statistically random.
- `omitted-raw-files.json`: hashes and sizes of selected raw `perf.data` and full
  decoded `samples.txt`, which are not duplicated as loose files here. Their
  complete original bytes remain in `original-artifact.zip`, so reproduction
  does not depend on the Actions artifact's 14-day retention.

The original per-case benchmark JSON is retained to bind inputs, source revision
and path mix. Its profile-instrumented timing values must not be appended to the
local 282-process timing campaign or used as an F-versus-candidate result.

## Reproduce the text derivation

`inspect_profiles.py` only reads an already downloaded/extracted artifact and
source files, checks hashes, copies small evidence and counts existing stacks. It
does not invoke `perf`, compile or run a benchmark. It expects the extracted run
directory, the original ZIP next to `ci-profile/`, the immutable-tree matching
working tree, and the registry paths recorded in the script. Invocation used:

```sh
python3 research/33-full-engine-round8/audit/ci-profile/inspect_profiles.py /workspace/scratch/9a14c82de1a3/ci-profile/run.PTzsBI
```

The separate [independent review](../CI_PROFILE_INDEPENDENT_REVIEW.md) and its
checker recompute counts directly from the retained ZIP, without an extracted
temporary directory or a new profile:

```sh
python3 research/33-full-engine-round8/audit/check_ci_profile_independent.py
```

All six selected attempts contain decoded `cpu-clock:u` samples and usable
multi-frame stacks. Preserve the report metadata warning
`Invalid HEADER_EVENT_DESC: nre=1 sz=144 (min 64)` in their `report.stderr` files;
the command/sample labels and checked counts supply the event identity. Missing
timestamps in decoded text prevent removal of preload/warmup samples from this
analysis. The ELF itself was not included in the artifact, so its recorded
SHA-256/build ID are receipts rather than a local re-symbolization result.
