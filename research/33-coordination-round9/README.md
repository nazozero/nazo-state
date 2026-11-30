# P9 — minimum transaction coordination

**Complete research delivery; no default promotion.** The candidate releases an
unobserved held-lock prefix once, then returns to F8's ordered blocking acquisition.
It proves a specific ordinary-reader progress improvement, but complete ordinary,
all-shard, stronger-control and durable observations prevent adoption.

Measured source: `ac4e5e838676e87426e218af969b6d25886b5979`, receiver F8
`cb6b816923bd6f074599e7eda7afed3dea2df7d5`.
[Draft PR #59](https://github.com/nazozero/nazo-state/pull/59) contains the complete
delivery; the production patch is only **30+/2− in store.rs**.

## Start here

| Purpose | File |
|---|---|
| Findings, scope, adverse results and decision | [REPORT.zh_CN.md](REPORT.zh_CN.md) |
| Minimal F delivery and exact receiver | [F_HANDOFF.md](F_HANDOFF.md), [patch](adoption/prefix-admission.patch), [binding](adoption/RECEIVER_BINDING.json) |
| Safe continuation / completed state | [RESUME.md](RESUME.md) |
| F8/P8/U inheritance and latest U9 boundary | [recovery](RECOVERY_F_U.md), [latest refresh](audit/LATEST_F_U_REFRESH.md) |
| Frozen experiment and CPU/tail qualification | [PLAN.md](PLAN.md), [PLAN.json](PLAN.json), [FROZEN.json](validation/FROZEN.json) |
| Exact semantic / liveness reasoning | [source review](audit/COORDINATION_SOURCE_REVIEW.md), [final semantics](audit/FINAL_SEMANTIC_REVIEW.md) |
| Full ordinary/native/durable results | [SUMMARY.md](results/processed/SUMMARY.md), [TABLES.md](results/processed/TABLES.md), [observations.csv](results/processed/observations.csv) |
| Independent arithmetic and rendered tables | [final numeric review](audit/FINAL_NUMERIC_REVIEW.md) |
| Actual normal ELF costs / ordinary worker identity | [FORMAL_ELF_REVIEW.md](audit/FORMAL_ELF_REVIEW.md) |
| Joint callback-boundary samples / scheduler counters | [PHASE_DIAGNOSTIC_REVIEW.md](audit/PHASE_DIAGNOSTIC_REVIEW.md) |
| Four preserved empty software profiles | [CPU_PROFILE_REVIEW.md](audit/CPU_PROFILE_REVIEW.md) |
| Lossless raw restore and checksums | [evidence/README.md](evidence/README.md), [final inventory](audit/FINAL_INTEGRITY.json) |

## Completed inventory

- Formal: **330 processes / 183,900,000 complete public calls**, all oracle-correct;
  all 330 CPU observations pass the predeclared raw sanity rules.
- Normal: 294 processes, 15 cases, three repeats, split throughput/latency passes.
- Durable: 36 processes, three cases, sync acknowledgment and clean reopen.
- Exact latency: 297 role histograms, 91,950,000 samples; 291 qualified P99.9 roles
  and six one-worker durable low-sample nulls.
- Native/full gate: 58 ordinary tests + 2 doctests; two targeted release controls,
  expected F8/reverse negative witnesses, fmt/strict Clippy.
- Diagnostics: 16 callback-boundary jobs; four software-profile attempts with no
  samples. Diagnostics do not substitute for normal performance or PMU evidence.

Read the archive instructions before following links into ignored expanded raw
directories such as `results/formal`, `audit/elf` or `validation/admission`.
Every original byte in those directories is preserved in the chunked archive and
was actually restored and compared with the originals. Normal ELF binaries are
not included; their identities and selected real machine-code evidence are.

The original matrix is finished. Analysis may be reproduced, but there is no
authorized purpose to replay completed IDs or select faster replacement runs.
