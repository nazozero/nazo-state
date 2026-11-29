# Issue 42: paid location, native placement, and expiry observations

This is the active continuation of #37, from fixed checkpoint
`1913b57fa0e561acf9b83e95c1f75e26e9434886`. Work is isolated on
`research/issue42-paid-location`; production main remains
`306d40af3cbf2fa591ddc7735064078ce2000903`. No main merge is authorized by
this work package. Rust **1.100.0**, Edition **2024**.

## Inherited evidence

The complete C1–C5 evidence and its adverse results remain under
`research/round5-integrated/`, at their original fixed commits. No previous
matrix is replayed to replace those observations. The next measurements test
new code paths in a single executable with matched controls.

Initial P/Q inputs were `94f5288` / `b2d44bb`. Later published completed
evidence has been inherited separately: P Round 6 final `2f89aa2b9ab9fb4de1cfcd6972629aac03c8a4b9`
(R5 data remains `98466791c8bf957151604f7786b564a4ac48e89e`),
Q Round 6 R3 `dcd79a70eea2dbd3939fddb242e87d7d79342efc`. I remains
`f069b7c3d36924916228ff1df2b6bf03745fe44e`. See [PQI refresh](audit/PQI_REFRESH.md)
for exact sources, reviews and chronological boundaries; no prior matrix was replayed.

## Completed sequence

1. Keep the old Box and arena ordinary reads; add symmetric direct ordinary
   reads with exactly the same key/hash/guard/TTL contract. Inspect actual ELF
   before measurements.
2. Keep the old prepared reads; add equally narrow positive coordinates, with
   full current-key revalidation and negative fallback. Separate construction,
   complete first resolution, all-resolved reuse, and random partial warmup.
3. Implement a direct-native strong control. Charge full-key lookup, native
   placement, every incoming deadline conversion, deletion/reinsertion,
   growth, destructor work, and retained high-water storage. Do not add an
   ownership or publication subsystem merely to accommodate the experiment.
4. Alternate measurements and proof: distinguish work truly eliminated from
   work moved into another operation, an unmeasured cache access, or stronger
   preconditions. Preserve sparse-expiry gains without calling them a general
   engine win.
5. Independent source/proof/numerical review before accepted conclusions.
   Publish source, actual binary fingerprints, all compact aggregate rows and
   exact continuation instructions. Keep this work and its review draft open.

## Contract and measurement boundaries

Inherited ordinary contract: native non-Clone Eq+Hash keys/values, guard-scoped
borrows, owned extraction, exact TTL and renewal, once-called declared-key
atomic transactions, and optional sync-before-publication lifecycle recovery.
Numeric locations are current-key hints, never borrow rights or durable origins.
Payload identity/commit decisions stay key-scoped. Outer addresses may move
between callbacks; permanent pinning and retained snapshots are not silently
added to ordinary reads.

Current host capability was reprobed; see `hardware/admission.json`. #35 is still the formal physical
admission gate. Guest timings may guide research; absent PMU events, physical
reservation, topology or NUMA evidence are not inferred from timings. Throughput
and closed-loop per-operation latency are separate passes, not service-arrival
claims. CPU/RSS/PSS scope and sampling resolution are explicit.

## Objective correction and completed checkpoint

Minimum necessary cost and best actual performance are the sole highest
objective; originality is optional. The completed C1–C3 package contains
12 matrices / **1,687 retained observations** and separate independent audits.
It does not establish a universal advantage over Baseline or Kevy Embedded.

Start with the [Chinese full report](REPORT.zh_CN.md), [decisions](DECISIONS.md),
[minimum-work model](theory/MINIMUM_COST.md), and [recovery entry](RESUME.md).
C1 isolates direct reads and equally narrow positive hints. C2 includes direct
native and conventional grouped Swiss complete paths, six byte engines, and
actual native lifetime/allocation accounting. C3 strengthens the existing
Baseline through unchanged 64/256/1024-shard native controls and its existing
256-shard byte default. Every old/new adverse result remains available.

The declared experiments are finished, not a queued background job. New work
requires a new falsifiable cost discriminator; no structure is retained for
originality or theoretical unity. Main is untouched and draft #43 remains
subject to external independent review.
