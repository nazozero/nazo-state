# Local publication: native complete-path experiment contract

Parent: #33 `94f52885509d9a7ae08798ee3c8f7d790ca2bac7`.
Toolchain: Rust **1.100.0**, Edition **2024**. This contract belongs to round
six; no earlier timing is reused. The new executable, exact Cargo.lock, source
commit and SHA-256 manifest must be fixed before a comparative campaign.

## Semantic admission

The production baseline is `Store` at
`306d40af3cbf2fa591ddc7735064078ce2000903`. Its ordinary read borrows only inside
one callback; `update` invokes an arbitrary `FnOnce` once; fixed-key
`transaction` atomically reads and applies changes under the union of affected
shard locks. Insert/remove return an owned old live value synchronously. It
does not promise a persistent whole-store snapshot or a borrow surviving an
operation. `resident_len` explicitly is not an atomic global snapshot.

The primary experiment must compare that contract. A new optimistic API that
can fail, retry a callback, delay owning return or admit weaker atomicity is
not an equivalent replacement. Such an API needs a separate named experiment.
The C4 Root implementation and ArcSwap of a complete map are useful historical
decompositions, but cannot be the only controls: their O(N) publication cost is
not imposed by this baseline.

Required controls are the actual production `nazo-state::Store` dependency,
and a paid lock variant using exactly the candidate's map layout, hash,
shard routing, key/value representation and allocation policy where feasible.
Report layout differences instead of crediting every difference to a new
publication protocol. Use the same deterministic build hasher for matched
routes. The chosen hasher is an experimental control, not a recommendation
for adversarial production keys. Constant hashes remain a separate correctness
and cost discriminator.

## Payload and observable work

The measured native value is non-Clone and owns initialized heap bytes plus a
String. A read dereferences native bytes, validates their relation to the
value's version and consumes a checksum. A write allocates and touches a new
value, derives its version from the exactly-once callback's current value,
publishes it and pays its ordinary retirement/destruction work. Benchmark
inputs are pure, but the implementation must not infer permission to replay a
user callback. Dynamic insert/delete, borrowed keys, complete collisions,
panicking callbacks and owned return are also correctness gates.

The accepted payload fill is `(version as u8) | 1`, always nonzero, so the
optimized constructor must retain the whole-buffer write instead of using a
lazy zeroed allocation. This corrects the early development smoke, which used
`version as u8` and permitted a `calloc` path for zero low bytes. The early
smoke does not establish that every payload page was physically touched.

No global allocation/drop atomic counter belongs in timed payload operations:
such instrumentation would create exactly the global contention under study.
Exact per-object ownership/destruction ledgers run in a separate correctness
or census process. Actual allocation and destructor code remain in timed
executables and are checked in their machine code. Timed runs verify final
native contents and total version increments against completed operations.

For paired transactions, both members change by one in one atomic operation;
matched paired reads must never observe unequal versions. Final version sum
is initial sum plus two times completed paired writes. Ordinary point updates
use initial sum plus completed writes. These checks do not claim a complete
weak-memory proof.

## First discriminating matrix

The executable API and exact condition list will be frozen before execution.
Use targeted conditions before an expensive Cartesian product:

| Question | Workload |
| --- | --- |
| Reader admission | one and three readers, no writers |
| Independent publication | one and four writers; exact different shards |
| Contended decision | four writers on one hot key |
| Mixed pressure | three readers plus four disjoint or hot writers |
| Intermittent conflict | a declared fixed mix of hot and private writes |
| Cross-shard atomicity | disjoint and overlapping two-key transactions |
| Native allocation cost | initialized 64-byte and 4-KiB buffers |
| Dependence on store size | small and larger maps with the same update footprint |
| Paused borrow | barrier-controlled pause inside one callback while unrelated operations progress |

The runner specifies 14 conditions, four variants, three repeats and separate
throughput/latency passes: 336 child processes at 400 ms requested windows.
Deliberately paused borrowers belong to the deterministic tests; the timing
campaign does not silently add a parked-reader delay. All variants use 16
shards and the same mixed-u64 experimental hash. Exact keys populate each
shard equally. Disjoint writer `w` addresses shard `2w`; its paired transaction
also addresses `2w+1`. A hot operation uses shard 0 (or pair 0/1). The mixed
pattern performs nine hot operations and one private operation per ten. Its
private group is `writer+1`, so writer zero's private key is distinct from the
hot key. Disjoint-only workloads retain group `writer`.
Point readers sweep all keys in disjoint runs, use the hot key in hot runs,
and choose the hot key nine times followed by one uniform selection in mixed
runs; that uniform selection can itself land on the hot key. Paired readers use the ordinary
transaction API with `Keep` changes; exclusive footprint acquisition is paid
equally by all variants.

One targeted condition has seven readers on the same hot key and no writer,
to test the cost of shared reader-count updates directly. Ordinary read
callbacks consume one indexed payload byte and the String's first byte. All
buffers and table sizes are powers of two, so experimental routing and byte
selection use masks instead of adding unrelated integer division to the
measured service path. All four variants use the same callback. This does not
alter the previous development smoke's callback or assign its timings to the
new source.

Disjoint means measured operations route to verified disjoint partitions, not
merely different keys. A constant-hash adversary necessarily violates that
distribution. Hot and mixed runs retain actual achieved reader and writer
rates together; a faster reader under a lower writer load is not an isolated
read-path improvement. If different public operations intentionally have
different progress contracts, say so next to the data.

## Timing, tails and completion

Run separate throughput and latency processes. Throughput does not place a
clock or shared diagnostic counter inside each operation. Check the deadline
in declared fixed-size blocks and report actual elapsed time, including the
last block's overrun. Sample every write in latency processes so batched
maintenance cannot alias a periodic sampler; read sampling uses deterministic
xorshift admission at approximately 1/16 and retains its actual sample count.
Its seed depends on the participant, and sampling occurs outside the service
timestamp. P95/P99/P99.9 and maximum are
operation-service observations with clock overhead included. No service SLO,
external-arrival queue, or open-loop claim follows from saturated worker loops.

Each worker completes 32 warmup operations, then waits at a readiness barrier.
The coordinator validates the initial sum, sets one `OnceLock<Instant>`, and
releases the start barrier. All worker deadlines and throughput denominators
refer to that common Instant. Delayed worker admission therefore consumes the
same window; `start_lag_ns` reports the maximum observed worker start lag for
each role. The original development smoke used per-worker start Instants and
retains that historical definition at its own source checkpoint.

Use three repetitions and rotate the four variants through three of four
positions per condition; this is partial order balance, not a complete Latin
square. Keep every run,
including reversals and unusually long tails. Quantiles may pool samples from
workers within one run; summary medians/minima/maxima combine per-run
statistics, not pooled cross-run latency samples. Never treat inverse
aggregate throughput as a request latency.

The measured update includes value construction, admission, staging,
publication, normal cleanup and any failed preparations performed by the
implementation. If cleanup is deferred, report work at final drain and a
lifecycle interval extending through complete native destruction. Also record
whole-process wall and CPU time, which include initialization, validation and
teardown. Separate census runs may inspect RSS/PSS and exact native identities;
post-operation retained counts are not continuous peak allocation estimates.

Each child is time-bounded, and campaigns run sequentially. A smoke test is
for executable/semantic/affinity admission and is not a comparative timing
claim. The first full campaign has a recorded source/binary manifest, seed,
order, duration, budget and command line. It refuses to overwrite an existing
receipt and preserves partial evidence on failure.

## Hardware and review boundary

Read current affinity, guest CPU identity and kernel. Probe PMU access again;
do not inherit an earlier successful or failed probe as a current observation.
Pin workers to separate admitted guest CPUs and reject failed pinning. Guest
CPU labels and affinity do not establish physical exclusivity, physical
topology, NUMA placement or isolation. Missing counters mean no cycles,
instructions, cache-miss or coherence-traffic claim. #35's formal hardware
gate remains unchanged.

Before interpreting timing, another reviewer checks the native operations and
actual optimized loops, matched API semantics and complete lifecycle
endpoint. Recompute every reported aggregate from retained compact raw rows.
The final evidence binds executable sources and binary hashes before and after
the campaign. Performance evidence is exploratory for this observed guest,
and a local advantage does not establish a generally faster state engine.
