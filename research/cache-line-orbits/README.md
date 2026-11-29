# Cache-line orbits and metric-aware identity moves

Fourth-round research tracked in [Issue #34](https://github.com/nazozero/nazo-state/issues/34).
Branch: `research/34-cache-line-orbits`. This directory contains research, not a replacement production engine.

The consolidated Chinese readout is [REPORT.zh_CN.md](REPORT.zh_CN.md).

## Frozen evidence

- Production baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
- Exact-orbit family (#26): `9ab062fb5cf074a67ec35a49772ce7c636f48e9d`.
- Exact identity / marked Graver (#28): `16a49082ccec43d00c354bae1e640487ecfb5a52`.

## Cost contract

A physical operation is charged for the union of read/written cache lines, dependency chains, executed instructions and branches, moved bytes, allocations, retained capacity, stable-owner indirection, and shared ownership transfers. Logical record movement is not hardware cost. Wall-clock timing is reported separately from model counts. Address proximity is not assumed to predict cache hit latency.

All implementations and measurements use Rust 1.100.0 / Edition 2024. Exact full keys, non-Clone values, deletion results and live-object addresses must survive all claimed operations. A single-thread map, a lock-wrapped map and the Nazo-State engine are different semantic tiers.

## Results and current candidates

1. The certified 79-state representation is implemented in a 64-byte owning
   cell, with direct finite plans, a dense decoder, an occupancy-stratified
   decoder and query-local bit planes. Native values are never cloned or
   relocated by descriptor transitions. The complete generic and exact-word
   maps have been measured from small working sets through millions of keys.
2. Equal-weight region-metric identity shortcuts and bounded typed-cell
   optimal support are proved under explicit restrictions. Unequal inline
   byte weights and a nearest-anchor finite-witness finder have concrete
   counterexamples. A small independent oracle checks exact identities and
   source/destination line-set domination.
3. The generic explicit-63 control falsifies the claim that recovering an
   unused fingerprint bit supplies a unique advantage. The exact-word tier
   makes that bit necessary, but complete map measurements still expose
   decoder, mutation and negative-query costs.
4. The subsequent **region-certificate family** retains complete u64 keys and
   spends physical arrangement on one necessary routing bit. Its variable
   occupancy controller needs at most one survivor move on insert and two
   on delete. A same-layout side-counter control isolates certificate reading
   from the other layout changes. Pair-order bit encoding is credited as
   prior art; no worldwide novelty or general map superiority is claimed.
5. A two-owner certificate predicate is proved equivalent on all legal field
   images and has smaller static wrapper code under both default and native
   ISA targets. Complete five-round read matrices do not establish a stable
   whole-map advantage. Its exact logical exposure and the mandatory first
   directory-line access set guide the next global representation experiment.

## Reading order

- [Hardware cost model](theory/HARDWARE_COST.md): state, lines, instruction
  dependencies, allocations and coherence, including what was not measurable.
- [Metric transport and finder boundaries](theory/METRIC_MOVES.md).
- [Inherited family compilation](theory/ORBIT_HARDWARE.md).
- [Full-key region certificates](theory/REGION_CERTIFICATES.md).
- [Stable native addresses and page reclamation](theory/ADDRESS_STABILITY.md),
  including why virtual-address stability alone does not prevent physical meshing.
- [Exact exposure of the certificate read path](theory/READ_COST_DECOMPOSITION.md).
- [Hardware feedback and regressions](HARDWARE_LOG.md),
  [counterexamples](COUNTEREXAMPLES.md), [prior art](theory/PRIOR_ART.md).
- [Measurement contract](measurement/METHOD.md),
  [concurrency contract](measurement/CONTENTION.md),
  [variable-key memory lifecycle](measurement/MEMORY_LIFECYCLE.md).
- [Source review](verification/FINAL_REVIEW.md) and
  [independent integration review](verification/ORBIT_REVIEW.md).
- [Final evidence audit and artifact hashes](verification/C9_AUDIT.json).

Raw CSVs and source/binary/command manifests are in `results/`. The validated
[all-round summary](results/summary.json) covers 27 datasets and 3,441 rows,
including 48 memory lifecycle snapshots. C2 dictionary
timings are explicitly historical: they predate the cyclic-miss correction.
All retained rounds, including slow results, belong to the evidence. Batch
timing quantiles are not individual-operation latency percentiles. Process
RSS/PSS is not a precise live-map or fragmentation measurement.

## Status

C0–C8 form successive committed research steps. The latest measured source is
`5d33bd54772429db84bc8147a2b4e120637f46f1`; it has passed 31 library tests,
all-target Clippy and separate default/native five-control smokes. All planned
measurements are complete; no background benchmark is running. See `RESUME.md`
for the result checkpoint, provenance rules and executable recovery steps. Production
source and main are unchanged; global routing and concurrency remain open
research problems rather than implied consequences of local theorems.
