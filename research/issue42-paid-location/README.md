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

The refreshed published inputs are P `94f52885509d9a7ae08798ee3c8f7d790ca2bac7`,
Q `b2d44bb17dd83dab6396c24504306b1cb71eec11`, and
I `f069b7c3d36924916228ff1df2b6bf03745fe44e`. Their full-engine limitations,
descriptor/lifetime counterexamples and dense-state reversals remain binding.

## Executable sequence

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

Current host capability must be reprobed. #35 is still the formal physical
admission gate. Guest timings may guide research; absent PMU events, physical
reservation, topology or NUMA evidence are not inferred from timings. Throughput
and closed-loop per-operation latency are separate passes, not service-arrival
claims. CPU/RSS/PSS scope and sampling resolution are explicit.

## Objective correction and current checkpoint

The user's latest direction makes minimum necessary cost and best actual
performance the sole highest objective; originality is optional. See DECISIONS.md.
C1's complete 210-throughput / 75-tail matrix is measured at `4a1eaea` and
independently checked. It does not establish an overall advantage over Baseline.
The next direct controls include the physical-native table and a conventional
logical hash-grouped Swiss table. Mature algorithms are retained when stronger.
See `RESUME.md` for the next action and `EXPERIMENTS.md` for the declared plan.
