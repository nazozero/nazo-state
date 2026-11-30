# P9 recovery checkpoint — complete, no default adoption

## Stop state

The formal controller finished once with exit 0: **330/330 processes,
183,900,000 timed public calls, 330/330 raw CPU qualifications**. There are no
missing receipts, unfinished attempts or observed failures. No P9 benchmark,
profile or phase diagnostic remains running or queued. Do not rerun this matrix
or resume any old P8/U campaign to replace an adverse observation.

The adoption decision is **keep F's existing production implementation**.
The 30+/2− held-prefix candidate is a validated research delivery, not a default
merge. Ordinary mixed50 P99.9, all-256 CPU/write-P99 and the stronger P8
reverse-release comparison prevent promotion. Durable outliers remain visible.

- [Complete Chinese report](REPORT.zh_CN.md)
- [F handoff and minimal patch](F_HANDOFF.md)
- [All absolute observations and direct ratios](results/processed/TABLES.md)
- [Independent final numeric review](audit/FINAL_NUMERIC_REVIEW.md)
- [Source review](audit/COORDINATION_SOURCE_REVIEW.md),
  [actual ELF review](audit/FORMAL_ELF_REVIEW.md),
  [final semantics review](audit/FINAL_SEMANTIC_REVIEW.md)
- [Evidence restoration](evidence/README.md)

## Fixed identity

Receiver F8: `cb6b816923bd6f074599e7eda7afed3dea2df7d5`.
Measured source checkpoint: `ac4e5e838676e87426e218af969b6d25886b5979`.
Branch: `research/33-coordination-round9`;
[Draft PR #59](https://github.com/nazozero/nazo-state/pull/59).
Later commits add reports/evidence; measured source and normal ELFs remain fixed.
Historical inheritance is in [RECOVERY_F_U.md](RECOVERY_F_U.md); the latest
public F/U/S refresh is separately in [LATEST_F_U_REFRESH.md](audit/LATEST_F_U_REFRESH.md).
Do not borrow unpublished U9 performance or overwrite F's later source files.

Actual compiler: Rust 1.100.0 (0ef1bc386 2026-11-09), Edition 2024.
Host reports AMD EPYC 9V74 and guest CPUs 0–8. Physical exclusivity is unverified.
All builds, full process lifetimes, analysis and archives use
`/tmp/nazo-state-round5-timing.lock`. Never replace its inode or interfere with
other research controllers that may still use it.

Normal ELF SHA-256:
`dd6584fc801e25758501fe09fc68af32aeab5a24343fb7f0acc94755e3fa0df0`.
Durable ELF SHA-256:
`cd4536ec1116c045b1fa182417665f89398135d1aee20cf47fb41cec8ecb1fb9`.
Both original local files are in
`/workspace/scratch/8fc155a8ccb5/artifacts/bin`.
**Do not use target/release/bench-coordination as a substitute:** it was later
built with the phases diagnostic feature. The frozen original copies did not change.
[validation/FROZEN.json](validation/FROZEN.json) binds 31 inputs and both original ELFs.
ELFs are not uploaded in the evidence package; source, hashes and selected actual
machine-code extracts are preserved. A rebuilt ELF does not inherit old identity.

## Completed gates and separate diagnostic contracts

- 58 ordinary debug tests + 2 doctests, fmt and strict Clippy passed.
- Two new release tests passed. F8/reverse expected read-progress negatives failed
  the intended assertion and passed the native lifetime control.
- 49 early normal smoke, 12 final metadata/durable admissions and 3 final
  CPU-bracket admissions are preserved separately from formal measurements.
- 294 normal observations / 179,520,000 calls; 36 durable / 4,380,000 calls.
- 297 exact role histograms / 91,950,000 latency samples; 291 P99.9 roles qualify.
  Six one-worker durable write distributions have 5,000 samples each and P99.9=null.
- Four software profiles / 9,600,000 calls had **zero stack samples** despite
  successful command exits. Do not infer hotspots from them or rerun for a winner.
- Sixteen phase diagnostics / 5,760,000 calls preserve joint samples and adverse
  all-256/overlap CPU observations. They do not replace normal performance.
- [Source-checkpoint CI](validation/SOURCE_CI.json) records all five workflows green.
  Delivery-head CI is reported in PR #59; source and data checks are distinct.

## Read-only replay

Start with the [archive instructions](evidence/README.md). They reconstruct all
raw receipts, exact stdout/stderr, admissions, phase/profile evidence, selected
ELF disassembly and full numeric JSON. Restore to a new directory, then copy the
restored evidence into a disposable checkout if rerunning the analysis.
Restoration and analysis launch no benchmarks. Preserve the sealed review files;
use a new output prefix for any new audit:

```bash
python3 research/33-coordination-round9/audit/independent_numeric.py \
  --final --output-prefix LOCAL_RECHECK
```

The original local ELFs can additionally be required with `--require-binaries`
only when their recorded paths still exist. Missing local ELF bytes are not a
permission to regenerate them and claim the old measured identity.

The compact Git artifact inventory can be verified without expanded raw data:

```bash
flock /tmp/nazo-state-round5-timing.lock taskset -c 0 \
  python3 research/33-coordination-round9/scripts/verify_package.py
```

No production follow-up is queued. A future implementation change requires a new
source/ELF identity and a concrete cost hypothesis, with ordinary mixed/read,
all-shard, lifetime and durability controls. Main/F/U were not merged or modified
by this delivery.
