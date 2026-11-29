# Independent measurement preparation and executable review

This reviewer authored the benchmark/runner and independently checked the
candidate's measured operation boundaries against its library API and the
previous #33 measurement failures. This is not an independent second-author
verification of the entire benchmark implementation. A final evidence audit
must independently recompute its data after the frozen campaign completes.

## Current verdict

The pre-campaign executable retains the required native accesses and
synchronization. Nine short smoke processes, 27 role rows, completed with
successful affinity and final logical-sum checks. These are smoke tests, not
comparative timing evidence. Their exact commands, source hashes, binary and
rows are in `results/smoke.json`.

The reviewed binary SHA-256 is
`7ff6057f87f34bddf057d818881c235873270de5f907153d72f3626e4c4abb78`.
Compiler is Rust 1.100.0, LLVM 23.1.5, Edition 2024. The selected instruction
evidence is in `results/benchmark-assembly-audit.json`. Rebuilding after any
code change requires checking that identity; this review does not bless an
arbitrary later binary.

## What actually remains in the optimized paths

`objdump -Cd` of the actual release binary shows the point methods called from
the timed reader loops, and update methods called from the timed writer loops.
This is stronger than compiling detached atomic wrappers. The whole-snapshot
paths were inlined, so their synchronization and native payload iteration were
checked inside the actual timed closures.

- Candidate point: root load, participant-slot `xchg`, validating root load and
  retry, hash/partition/exact-key lookup, tagged Entry-slot `xchg`, native byte
  and version loads, then clearing-slot `xchg`.
- Candidate whole snapshot: the acquisition and final release remain as two
  slot `xchg` operations on a successful attempt, with the native iteration in
  between. This does not count retries.
- Candidate update: actual payload allocation/initialization, metadata copy,
  root allocation and locked `cmpxchg` remain. The failure path destroys the
  private proposal, and the participant slot is released before return.
- ArcSwap point: actual ArcSwap protection/debt path, selected Entry Arc
  `lock inc`, root-protection release, native payload load and selected Entry
  `lock dec` remain.
- ArcSwap whole snapshot and RwLock whole snapshot retain their native loops
  and guard/ownership release. The RwLock snapshot owns a root Arc after
  releasing the lock; it does not hold the read lock while iterating values.
- ArcSwap update retains metadata/native-sharing staging, root CAS,
  reader-debt payment and ownership cleanup. The RwLock update validates its
  base root under the write lock, then destroys old state outside that lock.

**There is no hardware RMW-free read claim.** The candidate avoids shared
payload Arc reference counts, but SC publication/narrowing/return still costs
three participant-slot `xchg` operations for a point. The hypothesis is about
where synchronization happens and what retention it permits. Distinct reader
slots can avoid sharing the same payload counter; this is not a measured
cache-coherence reduction without PMU evidence.

The retained machine-code fragments are a selected-path audit, not a count of
retired instructions, a whole-binary proof or coverage of every exception path.
They do establish that the removed-atomic-control failure from round four has
not recurred in these principal timed paths.

## Semantic fairness and residual differences

All variants use non-Clone payloads with touched owned storage. Partial updates
retain unchanged native objects. Both baselines have sorted cached-hash
directories, RandomState hashing, partition-point lookup and exact full-key
comparison. Candidate descriptors contain a plain native pointer; controls
contain an Arc to a native Entry with key, payload and optional deadline.
Metadata copying and publication-specific ownership bookkeeping are charged.

Hash seeds differ between processes, and directory/allocator placements are
not exactly paired. The algorithms match at this organization level, but an
observed small timing difference is not uniquely attributable to reclamation.
The baseline is a targeted immutable-map control, not mature hashbrown map
performance; the same O(n) metadata rebuild is a strong explicit scope limit.

Point guards give up old-layout query rights before reading the selected
payload. ArcSwap/RwLock therefore clone the selected native Arc then release
the view; the candidate narrows the same slot to Entry. Whole-snapshot guards
keep complete old-layout query rights. Comparing those two API tracks as if
they offered identical retention would be invalid.

Every writer targets the same exact key, making actual conflicting updates
explicit. A complete measured update includes all failed proposals up to one
successful publication. Payload builders are known pure functions. The API
itself consumes failed private inputs; it does not silently retry arbitrary
FnOnce callbacks. Final state sums equal successful update counts, in addition
to checking payload self-consistency on reads. These are finite semantic
checks, not a complete concurrent-history or Rust weak-memory proof.

## Reclamation and timing interpretation

The candidate collector is a separate worker on vCPU0 and records pass count,
elapsed collection time, reclaimed views/objects and final retained counts.
Writer/read workers use distinct exposed vCPU IDs. The collector sleeps 200μs
after each pass; that is a declared policy, not a zero-cost automatic service.
Controls release Arc ownership in their normal reader/writer paths. Runner
whole-process CPU and wall time include startup, all concurrent workers,
final collection and eventual domain destruction.

Individual rates include ordinary online collector contention but not the
final drain as individual-operation latency. Both are reported. A retired
birth view may have contributed objects still reachable by current state, so
`retained_objects > 0` after draining old views can be necessary ownership,
not an unreachable-garbage leak. Separate lifecycle tests must establish exact
destruction and paused-reader retention.

The throughput process has no per-operation sample clock. Duration checks are
amortized over 64 reads/16 successful writes. The latency process samples point
reads 1/64, whole snapshots 1/1, and successful updates 1/4; writer samples
include retries. Quantiles include clock overhead. Rates from sampled windows
are not used as unsampled throughput. Reader rates are aggregate across
readers; inverse aggregate rate is not single-call latency. P99.9 from short
windows requires its actual sample count and full repeated-run range.

The execution host is a shared guest. The new cycles probe returns ENOENT,
not the EACCES retained by the parent. Exposed CPU model/affinity are available;
physical reservation, topology, NUMA and cgroup quotas are not. No coherence
traffic, hardware cycles, cache misses, or stable service-tail claim follows
from these exploratory times.

## Pending campaign audit

After the source checkpoint is committed and pushed: run the declared bounded
campaign, then independently recompute every summary numeric field from all
raw rows, verify source/binary identity before and after, inspect failures and
spread, and retain every reversal. No full campaign has been run by this
preparation review.
