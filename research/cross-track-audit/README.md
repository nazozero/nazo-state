# Independent cross-track scientific audit / 跨方向科学审查

Parent [Issue #21](https://github.com/nazozero/nazo-state/issues/21), branch
`research/cross-track-audit-20261129`, baseline
`306d40af3cbf2fa591ddc7735064078ce2000903`.

This directory contains a completed bounded audit of eight frozen research tracks
and new cross-track proofs/constructions. It does **not** claim a general state-store
algorithm, a complete engine speedup, a full external Lean rebuild, or global
originality certification. Issue #19 remains independent and unfinished.

## Start here

| Need | Entry |
|---|---|
| 完整中文科学评估 | [REPORT.zh_CN.md](REPORT.zh_CN.md) |
| 数学关联图、精确推导与适用条件 | [CONNECTIONS.md](CONNECTIONS.md) |
| 被挑战的共同隐含假设 | [ASSUMPTIONS.md](ASSUMPTIONS.md) |
| 排序与阶段验收、可执行任务 | [NEXT_RESEARCH.md](NEXT_RESEARCH.md) |
| 最终检查点、Issue、PR、下一行动 | [HANDOFF.md](HANDOFF.md) |
| 可移植恢复和验证命令 | [VERIFY.md](VERIFY.md) |
| 实际覆盖、关联任务与证据等级 | [COVERAGE.md](COVERAGE.md) |
| 根审查修正与验证记录 | [ROOT_REVIEW.md](ROOT_REVIEW.md) |
| 历次过程与恢复 | [JOURNAL.md](JOURNAL.md), [RESUME.md](RESUME.md), [CONTRACT.md](CONTRACT.md) |

## Detailed evidence

- **Encoding, finite construction, algebra:** [audit](encoding/AUDIT.md),
  [37-item ledger](encoding/RESULT_LEDGER.csv),
  [two-probe theorem](encoding/PERMUTATION_TWO_PROBE.md),
  [three-probe tree](encoding/EXCHANGE_TREES.md), [recovery](encoding/README.md).
- **Concurrency, expiry, lifetime, dependency:** [claim ledger](lifecycle/CLAIM_LEDGER.md),
  [numerical audit](lifecycle/MEASUREMENT_AUDIT.md),
  [adversarial cross-review](lifecycle/CROSS_PROOF_REVIEW.md).
- **Frozen unfinished #19 and exact decoder reduction:**
  [claim ledger](complexity/CLAIM_LEDGER.md), [numerical audit](complexity/NUMERIC_AUDIT.md),
  [minimum-cut proof](complexity/GRAPHIC_DECODER.md).
- **External mathematics and dynamic interfaces:**
  [source audit](sources/MATHEMATICAL_SOURCE_AUDIT.md),
  [40-entry provenance](sources/SOURCE_PROVENANCE.json),
  [marked Graver corollary](sources/MARKED_GRAVER_RECOURSE.md),
  [dynamic representation interfaces](sources/DYNAMIC_REPRESENTATION_INTERFACES.md).

New Rust uses exact **1.100.0 / Edition 2024**, is standalone and safe, and lives
only in this research directory. Independent Python checkers use the standard
library. Original benchmark matrices were not rerun. Stage-specific correctness,
cost accounting and retained failures are part of every result.
