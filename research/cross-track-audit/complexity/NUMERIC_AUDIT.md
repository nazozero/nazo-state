# Independent numerical audit of #19's unfinished frozen record

Frozen evidence `1b5bcdfc0eb781f31b51ea8292c8fd1b339af120`; measured source
`3f6ebc0462f7226d4aa4c60ae2fca5e7c7d98e3b`. This audit does not update #19 or
attribute final conclusions to its active researcher.

The new standard-library checker was published in audit checkpoint C4
`f91e6c3444f85b18041320b1673774890db42714` before execution. It imports no
original checker and launches no original binary. All checks passed:

- 228 requested cases in the declared randomized order, three repetitions of
  all 76 variant/workload cells; no failed or discarded row.
- 36 independently reconstructed traces, read/final digests and exact counts.
- 933,888 decoded raw latency samples, all sampling indices and 456 complete
  quantile objects, including empty read/write samples.
- Lazy active flush, sampled-flush, pending-entry scans and final-drain hint
  maintenance counts; all exact source-capacity formulas for scalar stores.
- 14 recorded source fingerprints and build-manifest/source identities.

`numeric-audit.json` retains all 76 descriptive cells and source/input hashes.
The original executable is not present in the frozen Git evidence and was not
replayed. Recomputed digests validate arithmetic consistency of recorded
outcomes, not every intermediate read or the provenance of a missing binary.
Separate mathematical/finite correctness evidence must still be assessed.

## Observed component results, all repetitions retained

Ratios below are variant median time divided by direct-array median time in the
same cell. Values above one mean slower. These are tiny fixed-index scalar
diagnostics on a host without verified physical exclusivity.

| Variant | Cells | Cells with smaller active+drain median | Active+drain ratio range | Recorded required setup+active+drain ratio range |
| --- | ---: | ---: | ---: | ---: |
| eager RIR | 12 | 0 | 1.3850–3.8255 | 1.3869–3.9391 |
| complementary-pair parity | 12 | 1 | 0.9916–1.6711 | 0.9916–1.6711 |
| six-group parity | 4 | 0 | 1.5884–5.5608 | 1.5897–5.5610 |
| literal lazy log, limit 8 | 12 | 0 | 1.9825–11.4208 | 1.9867–11.4366 |
| literal lazy log, limit 64 | 12 | 0 | 2.2391–31.7784 | 2.2435–31.7925 |
| unchanged Nazo scalar adapter | 12 | 0 | 2.5796–6.8987 | 2.5797–6.8990 |

The single pair-parity median 0.84% below direct is not an established gain:
three repetitions and this tiny shared-host screen provide no such confidence
or generality. The Nazo adapter preserves more internal machinery; the direct
array is a mechanism control, not an equivalent replacement engine.

For eager RIR, the exact hint-update counts per update are 3,4,11 and the
query-word reads are 4,13,28 at (k,d)=(2,1),(3,1),(4,2). These representation
counts explain why ordinary direct indexed lookup is a demanding control;
they do not refute the original restricted-access RIR task, another encoding,
or the mathematical method's use in its SAT proof.

## Cost boundary corrected explicitly

The recorded-required-setup total adds constructor time and, for eager/lazy,
their required Shape/support construction. Shape construction for direct,
pair, group and Nazo is harness preparation, not a required algorithmic cost;
their actual whole-child wall times retain it separately. All lazy hint work
is counted through final drain, including the last partial buffer.

Neither `active+drain` nor the setup-augmented sum includes a separately timed
drop/deallocation of the store or Shape. Whole-child wall time includes those
and also trace creation, reference execution, warmup, sampling setup, validation,
formatting and process overhead. It cannot be called isolated store teardown
time or used to reconstruct one. Allocator bookkeeping and Nazo's owned bytes
are not supplied. PMU counts are absent, not zero. Therefore the data support
the three named timing views, not an invented fully isolated lifecycle metric.

This is a reporting/accounting limitation of the preserved screen, not evidence
that a slow prototype's entire theoretical direction is impossible. No new
benchmark is needed merely to change the wording. A later candidate's experiment
must explicitly define construction, maintenance, observation, drain, destruction
and retained-space boundaries before any complete lifecycle comparison.
