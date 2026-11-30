# P9 complete public-call controls

The normal harness is derived from P8 commit
`59527a8b240287a2d679ae6d805c5463b75e9806`, file
`research/33-full-engine-round8/unlock-order/harness/src/main.rs`.
Its existing payloads, exact nearest-rank distributions, split throughput/latency
passes, expected-state checks, full teardown and byte/Kevy contract separation
are retained. Old P8 measurements do not apply to this source or its new ELF.

## Command

```text
bench-coordination MODE BACKEND OPERATION PATTERN THREADS OPS_PER_THREAD READ_PERCENT BYTES PASS KEYS SHARDS PAYLOAD
```

- MODE: `native` or `bytes`.
- BACKEND: `f8`, `reverse`, `candidate`; `kevy` is admitted only with `bytes`.
- PASS: `throughput` or `latency`. Use default features for normal performance.
- PAYLOAD: native `scalar`, `vec` or `inline` (exactly 4096 bytes); bytes uses `vec`.
- OPS_PER_THREAD must be a positive multiple of 100. READ_PERCENT is the read
  percentage, so a workload with 20% writes uses `80`.
- KEYS and SHARDS are powers of two; KEYS >= SHARDS >= 2.
- The main thread is pinned to guest CPU 0 before setup. Workers require guest
  CPUs 1 through THREADS, with at most eight workers. Failed affinity aborts.

| Operation | Read call | Write call | Mapping |
|---|---|---|---|
| native `point` | ordinary borrowed read | callback update, incrementing one version | uniform / hot / disjoint / shard |
| native `pair` | two-key Keep transaction, acquiring write guards | original equal-version two-key transaction | uniform / hot / disjoint / shard |
| native `txchurn` | Keep transaction on the occupied member | delete occupied key and insert its paired neighbor | uniform / hot / disjoint / shard |
| native `pair-point` | ordinary read of the selected pair's first key | original two-key atomic increment | uniform / hot / disjoint / shard |
| native `overlap-point` | ordinary read of the selected pair's first key | increment each of two partially overlapping keys independently | overlap only |
| native `all256-point` | ordinary read across the full key set | one transaction declaring a key in each of all 256 shards | uniform only; scalar only |
| bytes `point` | borrowed byte read | public insert including value copy and synchronous returned-old-value Drop | uniform / hot |

`overlap-point` requires at least two workers. Worker t accesses the same offset
in physical shard t and shard (t+1) modulo worker count. This creates partial
intersection and a wraparound caller order; it does not impose the original
pair case's equal-version invariant. Final per-key increments are checked exactly.

`all256-point` selects a column within each physical shard, so each write declares
256 distinct keys spanning all 256 shards. The callback validates that column's
versions match before incrementing all 256. Point reads remain ordinary reads.
The scalar-only restriction keeps this a broad-coordination control rather than
introducing a 256 x 4-KiB staging-array stack/copy workload.

## Measurement and correctness scope

Each native value is non-Clone. Constructors remain inside native write callbacks,
and the entire public operation returns before its latency sample ends. The byte
adapter copies its input inside the measured put call and immediately destroys
any owning old-value return. No retirement work was moved beyond the call.

The reported operation unit is one completed public call. `write_keys_per_call`
makes the 1 / 2 / 256-key distinction explicit; throughput from different operation
contracts must not be treated as interchangeable. Each role has its own exact
nanosecond histogram. Qualified P99.9 remains null below 100,000 samples; the
separately named empirical order statistic is not a qualified P99.9 claim.

Every successful process validates the full final state before printing one JSON
record. Native Store destruction is synchronous and separately timed. The inherited
Kevy byte path explicitly drains payloads, but empty table capacities/background
shutdown can outlive Store Drop; that difference remains in the output contract.

Process and worker CPU clocks retain raw before/after values and their deltas.
Worker getrusage switch counters retain both snapshots. `/proc/thread-self/schedstat`
is read before and after each worker loop and preserved as raw text (or an explicit
read error). These snapshots have different boundaries from CPU clocks and cannot
attribute an individual tail sample or infer exact blocked time by subtraction.

The optional `census` feature checks complete native constructor/destructor counts
and marks timing inadmissible. Optional `phases` retains the inherited callback
boundary sampler; those data are diagnostic and do not replace normal performance.
No source or ELF is implicitly qualified by this README: root must run admission,
freeze identities, and execute the declared panel under the shared timing lock.
