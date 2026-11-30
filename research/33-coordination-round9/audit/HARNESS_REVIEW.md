# Independent P9 harness and finite-plan review

**Static method admission passes for the stated contracts.** This reviewer read
the source, Cargo inputs, plan and runner, and independently recomputed plan
inventory/arithmetic. No harness, campaign, compiler or benchmark was executed
by this reviewer. Execution admission, actual ELF binding and measured-result
qualification are separate gates, not implied by this review.

## Reviewed identities

| File | SHA-256 |
| --- | --- |
| `bench/src/main.rs` | `12776e090232ab85a1db83220978be87294745799c9ded73a5ff7e9e3486c45d` |
| `bench/src/bin/durable.rs` | `e1836e1267985891146f6f243ac134ce5665fce8632659795318412e4097303b` |
| `bench/Cargo.toml` | `c5c6d312f60df7b94ad646b3c1552d600aeb668a02fbee0a35d9f334b4889c91` |
| `bench/Cargo.lock` | `e9ec098846963b2b5f554ae9472101426d2cc258f26ac245f881b5036e4e6388` |
| `scripts/run_plan.py` | `aa534d9c1dd8b1e9522afd465594234737b0c084aaa9f6c3ac13a1709e0de8f1` |
| `scripts/make_plan.py` | `09ff8781ea8964e56263e94e263a6d2fa4d666f215b003536c4c273d49864514` |
| `PLAN.json` | `13e9c352159bf2ee73867c33105de16d945865b5154bfe5f3e17ac52e56fa844` |

The normal binary links the F8, reverse-release and candidate crates through
separate package identities. Cargo paths resolve to the intended checkout and
two baseline directories. The lockfile pins the dependencies; release uses
thin LTO and one codegen unit. Normal performance must use default features:
`census` changes destructors/atomic work and `phases` adds instrumentation.
P8 historical measurements do not qualify this source or a rebuilt ELF.

## State and operation contracts

Let `p = keys / shards`. Native keys are selected using the same deterministic
DefaultHasher and high-32-bit shard mapping as all three Store variants. Both
sizes are powers of two, so the admitted indices are in bounds.

| Operation | Read role | Write role and final-state oracle |
| --- | --- | --- |
| `point` | Ordinary borrowed point read | Increment the selected key; expected counts sum its writes. |
| `pair` | Full two-key transaction returning Keep | Increment both pair members; callback checks equal versions. |
| `txchurn` | Keep transaction inspecting the occupied member | Delete that member and insert its partner; expected write parity chooses final occupancy and version. |
| `pair-point` | Ordinary read of the first pair member | Same atomic two-key increment as `pair`; expected increments both keys. |
| `overlap-point` | Ordinary read in worker t's shard | Increment keys at one offset in shards t and (t+1) modulo worker count. Expected sums both endpoints independently; equal versions are intentionally not assumed. |
| `all256-point` | Ordinary read across the full key set | Declare one key in every shard at one column, check equal versions, increment all 256. Expected counts increment that entire column. |

`pair-point` uniform means uniformly selected **pairs with reads of the first
member**, not reads over every key. Its `shard` pattern means distinct keys in
the same pair of different physical shards, not a two-key transaction inside
one shard. Disjoint pairs occupy shards 2t/2t+1. The overlap ring includes a
wraparound caller order; the Store still determines acquisition order. All256
uses 256 distinct keys and exactly 256 shards. The scalar restriction avoids a
large inline payload staging array, but the full call still includes hashing,
duplicate checking, sorting, 256 lookups, callback/publication and destruction;
it is not a bare lock-only benchmark.

The ordinary bytes controls contain no transaction or checkpoint. They are
independent regression controls, not a reproduction of U's four-worker fixed
arrival experiment. The Nazo byte adapter copies input and synchronously drops
the owning previous value inside each call; Kevy uses its borrowed `get_with`
and normal `set`. Different endogenous hash algorithms/shard mappings remain a
product-path difference, not an isolated table or lock comparison.

Native values are non-Clone, with constructors inside write callbacks. Replacement
and removed-owner destruction remain inside the completed public operation.
The census birth formula correctly distinguishes two changed keys from number
of new values: pair/overlap construct two; churn constructs one; all256 constructs
256. Aggregate creation=destruction is not per-owner exact-once proof; the separate
native correctness tests supply that stronger evidence. Timed native reads
inspect a payload probe; timed byte reads check key identity and a probe. Complete
payload validation occurs at final-state verification, not on every timed read.

## Counts, samples and finite execution

Because 37 is coprime to 100, `(37*op + 17*thread) mod 100` visits each residue
exactly once per 100 operations. OPS is required to be a multiple of 100, so
each worker performs exactly `OPS/100 * READ_PERCENT` read-role calls. Keep
transactions remain explicitly labeled as such. Every worker completes all its
fixed calls; there is no duration cutoff or discarded slow worker.

Independent JSON arithmetic found **330 unique jobs**, comprising 294 normal
and 36 durable, with the exact backend/pass/three-repeat inventory and matching
CLI arguments. Counts are **179,520,000 normal + 4,380,000 durable = 183,900,000
public calls**, not key updates. See [independent arithmetic](PLAN_STATIC_ARITHMETIC.json).

- Normal mixed20 has 800,000 read and 200,000 write samples per latency run.
- All256 has 120,000 read and 120,000 write samples per latency run.
- Every other nonempty normal role has at least 200,000 samples. Pure read/write
  cases leave the absent role empty; it has no percentile.
- Durable four-worker writes and eight-worker mixed roles each have 120,000
  samples. Durable one-worker has only 5,000 writes: P99.9 must remain null.

The normal and durable quantile functions sort exact integer-nanosecond values,
retain exact value/count histograms, and use nearest rank `ceil(n*q)-1`.
Qualified P99.9 is null below 100,000 role samples; normal `empirical_p999_ns`
does not bypass that gate. The empty-role and throughput-pass representations
differ from populated latency distributions and must be handled accordingly.
Histogram count sums, role counts and quantiles require independent verification
from the retained outputs before claims. These closed-loop service distributions
are neither open-arrival queueing latency nor a stationarity/SLO certificate.

The 1,000-call normal warmup is read-only: ordinary reads or Keep transactions,
including for later pure-write workloads. It does not warm actual changing writes.
Fixed batches can become less contended as early workers finish; per-worker start
lag/end times must stay visible rather than being treated as a steady-state run.

## CPU, lifecycle and persistence scope

Normal process phase CPU/wall begins before releasing the start barrier and ends
after all joins. It includes worker schedstat/getrusage snapshots, metadata JSON
construction and exit/join work. Worker CPU deltas cover the operation loop;
their intervals differ from schedstat and switch snapshots. Latency is the whole
public call and ends before histogram push. Throughput pass has no per-call
latency clock; CPU/op used for normal comparisons should come from that pass.

The separately reported normal full lifecycle begins at store construction;
native key selection/expected-count preparation and byte input vectors precede
it. It includes setup, worker preparation/warmup, timed work, validation, memory
observations, drain and Store Drop, but not final histogram sorting/JSON output.
Kevy payloads are explicitly drained; empty table capacity/background teardown
may outlive Store Drop. It is not an equivalent final-reclamation guarantee.

Durable writes are real two-key read/modify/write transactions on logically
worker-owned pairs, with native construction and synchronous retirement inside
the call. The original WAL/Committer and sync-before-publication remain active.
Fresh workspace directories reject tmpfs/ramfs; failures retain the directory.
Full current-state and clean-reopen checks verify every acknowledged version
and payload. This is not a kill/power-loss experiment. There is no durable warmup.
Default RandomState routing differs between processes: logical pair separation
does not guarantee physical shard separation, and three-repeat timing differences
cannot isolate admission cost from that routing variability.

`complete` in the runner currently means successful exit, `correct=true`, and
the expected public-call count. It is **not** metric qualification. Final audit
must retain invalid/missing CPU snapshots, source/CLI mismatches, clock anomalies,
role/histogram inconsistencies and incomplete observations. Numerical CPU
qualification rules must be declared before formal collection; unqualified
metrics must not be rehabilitated by choosing a tolerance after seeing results.
No clock subtraction may be called exact blocked time or coherence traffic.

## Issues found and corrected before source freeze

1. **Churn metadata:** the original `write_keys_per_call` reported one for
   txchurn despite Delete+Put on two keys. The reviewed normal source now uses
   `1..=4 => 2`; its one-new-value census multiplier correctly remains one.
2. **Duplicate queued controllers:** the original receipt existence check was
   before flock only. It is now repeated after acquiring the shared lock, and
   the initial attempted receipt uses exclusive creation. An existing attempt
   is never replayed merely because it is incomplete or adverse.
3. **Receipt preservation:** completion now writes a same-directory temporary
   file, fsyncs, atomically replaces and syncs the directory. Initial attempts
   and gzip archives use exclusive creation, file fsync and directory fsync.
   Interruption before final replacement retains the earlier attempted state.
4. **Queued stale inputs:** each job now rechecks PLAN, every frozen input and
   actual ELF under the shared lock before spawning. The initial attempt receipt
   is persisted first. Launch OSError is explicitly retained as launch_failed.
5. **Controller death:** `pass_fds=(lock.fileno(),)` keeps the same flock open
   description alive in a surviving benchmark child if its controller dies.
   These harnesses use threads, not independent external server processes.

The runner holds the lock through setup, measurement, verification, process exit
and compressed archival. `subprocess.run` kills/waits for its child on timeout;
captured output and failure status are retained. Disk pressure stops unattempted
jobs. Archive/storage failure may leave an attempted or partial artifact; it must
remain unavailable, not be relabeled complete or silently replayed. This static
review does not claim that process-kill/ENOSPC recovery was dynamically tested.

## Decision boundary

No unresolved source/method blocker remains for the declared panel after the
corrections above. Root still owns actual admission, final immutable source/ELF
binding, precise metric qualifications and campaign completion. Ordinary byte
read/mixed controls, disjoint native controls and all adverse repeats remain
binding; low-shard hotspot progress alone cannot justify default adoption.

## Final frozen-source addendum

The durable file subsequently froze at SHA-256
`79e9c60f5f4d5c1992ba11592852ef42167fa79362d40d5603dd54f652b87b9a`,
inside source commit `ac4e5e838676e87426e218af969b6d25886b5979`.
The reviewer reread the actual final source: each worker's wall start precedes
its thread CPU-before probe and its wall end follows its CPU-after probe.
This supersedes the durable file identity in the original prefreeze table;
it does not rewrite the historical review identity. The independent raw auditor
checks the final current and Git bytes against `validation/FROZEN.json`.

For both normal and durable coordinators, the exact probe order remains
process CPU-before → wall begin → release/join → wall end → process CPU-after.
Thus process CPU covers a slightly wider interval than throughput wall, including
the outer probe/coordination work. Those two intervals are not identical, and
their difference cannot be recovered from the saved endpoint values. Worker
CPU/window monotonicity, worker CPU ≤ enclosing worker wall, summed worker CPU ≤
process CPU, and process CPU ≤ nine times phase wall are the unchanged
predeclared raw admission checks. The last inequality is a conservative numerical
sanity rule here; passing it does not prove exact process/wall alignment,
physical exclusivity or an off-CPU decomposition.
