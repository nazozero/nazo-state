# Persistence regression follow-up (#49)

Date: 2026-11-30 (Asia/Shanghai). Parent evidence:
`fea801e0e62a8936300f9520768d37836c7986ab`.

## Questions and boundaries

1. Does the preceding writev/lazy-clock candidate reproducibly worsen single
   worker 64-byte tails or four-worker 4096-byte throughput on this host?
2. Which work accounts for any difference: shard acquisition, serialization,
   commit queue, frame preparation/submission, synchronization, or scheduling?
3. Can preparing the existing frame in its serialization buffer remove work
   without adding a policy, weakening the format, or changing publication?

The preceding 75-run matrix is inherited, not silently replaced. Its separate
processes used independently seeded RandomState maps; worker-disjoint keys do
not imply shard-disjoint contention. Existing CPU profiles include recovery and
cannot identify steady-state serialization cost by their total percentages.

## Controls

- Baseline: the preserved `306d40af...` snapshot.
- Lazy only: baseline with the prior durable.rs lazy-clock change.
- Writev only: baseline with the prior journal.rs batching change.
- Prior: the exact preceding production snapshot.
- Candidate: explicitly recorded new production files; no promotion in advance.

All variants share one executable. A separate fixed-hash build uses
BuildHasherDefault<DefaultHasher> only in generated benchmark copies, for an
identical key-to-shard topology. Production/default-hash measurements retain
RandomState and record the topology rather than pretending it is matched.

## Campaigns

- Correctness first: ordinary tests, complete payload/cardinality/recovery,
  byte-format compatibility, actual write/sync failures and atomic transactions.
- Factorial diagnostic: baseline/lazy/writev/prior plus the new candidate, two reported regression
  scenarios, four balanced repeats, 100,000 operations per observation, fixed
  topology. Record every planned observation and all negative outcomes.
- Complete default-path matrix: baseline/prior/candidate and fixed Kevy/Redis/
  Valkey controls; write 64 B with 1 and 4 workers, write 4096 B with 4 workers,
  atomic tx2 64 B with 4 workers, mixed50 64 B with 4 workers. Three repeats,
  100,000 calls each. Tx2 Kevy uses one shard because its cross-shard logs do not
  provide the same atomic recovery unit. All successful-ack durability controls
  retain their documented failure/corruption/transport differences.
- Separate lifecycle (three Nazo versions, two payloads, two repeats) and
  instrumented phase/syscall observations. Never pool
  instrumentation into normal speedup figures. No permission-policy changes.

All local compilation and measurement uses
`/tmp/nazo-state-round5-timing.lock`. Data lives on the observed ext4 workspace,
not tmpfs. Affinity, toolchain, executable/source hashes, filesystem, timing,
CPU, RSS/PSS endpoints and worker completion times are recorded. The host is a
virtual machine; no physical power-loss or exclusive-device claim is made.

No slow-run exclusion, rerun-until-win, adaptive batch delay, hidden sync policy
change, or global performance claim from a local microbenchmark. Three/four
repeats provide descriptive evidence rather than an SLO guarantee. A candidate
with unresolved regressions remains a research result, with exact adoption
boundaries delivered to F.

Local preflight measured about 1,445 single-writer operations/s, with the
workspace's slower sync path. The full acceptance and ablation campaigns run on
separate isolated CI guests. They are not pooled across hosts. Local smoke,
correctness, and short diagnostics remain separate. This execution placement
was fixed before any new formal observations.
