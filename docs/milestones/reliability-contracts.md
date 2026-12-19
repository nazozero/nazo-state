# Reliability contract separation: stage adoption

The product owner accepts #92 as a staged engineering milestone, subject to the
final documentation delta and CI checks. This is not a formal production release,
full performance non-regression qualification, or direct-replacement qualification
against Kevy Embedded, Redis or Valkey.

## Accepted contract and final documentation delta

The [independent audit](https://github.com/nazozero/nazo-state/blob/46c57bebd9e590a3d78bcea0f2725afe50f2fc4a/docs/audits/92-independent-adoption/REPORT.md)
signs the limited Memory, WriteStore, fixed completed-prefix barrier and Sync
contracts on `1c61ec1d114f88221fb79abda2dbc058ca0b823b`, including DOC-1.
The only subsequent correction is documentation: terminal checkpoint journal I/O
failure invalidates the handle; preparation errors in serialization, deadline
conversion or clock sampling do not themselves invalidate a healthy handle.
No runtime change is needed or included.

Memory remains the default. Supplying only a service persistence directory still
selects Sync. WriteStore and service Write mode remain explicit choices. Successful
Write is not stable-storage confirmation; applications request a prefix barrier
or checkpoint when needed. See [the contract](../operations/reliability.md).

## Risks explicitly accepted by the product owner

- Original short-window Memory throughput: **-10.3%**.
- Original Memory CPU/op: **+24.6%**; P99.9: **+46%**.
- Sync single-round P99.9: **+66.7%**.
- Ordering reversals and passing targeted medians do not establish full
  performance non-regression or resolve the adverse rounds.

All original adverse results remain. G3 external-resource recovery, real device
power-loss qualification, trusted-clock assumptions, cross-instance dependencies,
long-term resource bounds and full competitor replacement remain limited or
unqualified as stated in the audit. No performance matrix is repeated for this
documentation correction. No new persistence research or formal release is made.

## Immutable evidence and merge identity

| Identity | Role |
|---|---|
| `5498d2ee9c779de99644a19342225681ce82d7e4` | Remote main verified before stage adoption |
| `3c439011f05ada6fac7a11abcede1ac4f17c712d` | Original frozen candidate and author evidence |
| `fe836dc19fd18530ec070e8b8954ff755b4ee3fa` | C evidence consolidation and controls |
| `8d780da73b796236ce518691498eceb930fc778e` | Final technical review |
| `1c61ec1d114f88221fb79abda2dbc058ca0b823b` | DOC-1 candidate signed by the independent audit |
| `46c57bebd9e590a3d78bcea0f2725afe50f2fc4a` | Independent adoption audit; its signature remains tied to 1c61ec1d |

The original Git objects and evidence remain unchanged. The full pre-merge delta,
dependency locks, final documentation-only delta and CI are checked before merging.
The [#92 merge receipt](https://github.com/nazozero/nazo-state/pull/92) records the
actual merge commit, its main CI and source-manifest digest after completion.
With that receipt, this reliability-contract workstream is closed. Subsequent
work returns to complete-engine performance under equivalent reliability contracts.
