# Resume checkpoint C4 — observation gates, source freeze

Issue [#37](https://github.com/nazozero/nazo-state/issues/37); independent branch
`research/round5-integrated-state`; production baseline `306d40af3cbf2fa591ddc7735064078ce2000903`.
No main merge. Rust 1.100.0 / Edition 2024, pure synchronous Rust engine.

## Completed evidence and actual decision

C1 retained 129 rows; C2 retained 96; C3 retained all 180 rows with unchanged
source/binary gates. C3 measured source is
`f55434da87400b255d91ad5ab5f4a2f4d4aa5c6d`. At 65,536 keys, fixed-slot Single
reduced the full sparse-expiry cycle from Pair 32.290 us to 20.772 us, but
route/cached remained 11.188 us. Ordinary read/renewal/transactions/churn did
not establish a complete-engine win. See hardware/C3_RESULTS.md and all ranges.
Cross-checkpoint absolute timing is not causal speedup evidence on this guest.

C4 is implemented, independently reviewed and tested: four matched 48-bit
fingerprint modes H1 inline eager, H2 inline lazy, H3 side-array eager, H4
side-array lazy. Exact native records and full hash/Eq remain authoritative.
The scalar gate is only a safe rejection certificate. It is not the complete
state quotient, and standard lazy caches/bit packing are not novelty claims.
Native owned return, callback borrowing, atomic FnOnce transactions, TTL and
origin-aware file recovery work in all four modes. Core uses no unsafe.

Full root validation: 57 tests pass in both debug and release (38 unit,
6 durable, 3 gate, 10 semantic); ignored crash helper invoked by passing parent;
debug rustdoc passes with zero examples. Strict all-target/all-feature Clippy
and fmt pass. Independent selected bundle has 47 passes, not 47 extra tests.
Receipts: audit/c4-validation.json, audit/independent-c4.md and external smoke.

## Frozen next experiment

No C4 timing result exists at this source freeze. Run all 294 internal rows
once, serially, with no source edits or other builds during measurement:

```sh
python3 research/round5-integrated/hardware/internal_matrix.py \
 --output research/round5-integrated/hardware/results/c4-internal \
 --scratch /workspace/scratch/868b60a32ca6/evidence/c4-internal \
 --sizes 4096,65536 \
 --workloads read,miss,renew-extend,tx2,sparse-expire,stale-expire,churn \
 --kinds baseline,packed,route-cached,inline-eager,inline-lazy,side-eager,side-lazy \
 --ops 1000000 --sweep-ops 20000 --repetitions 3 --shards 16 --cpus 0 \
 --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo
```

The extension stream is now monotone per key. Stale-expire performs a due Put,
a future Put and a complete sweep; no record should expire. This exposes the
cost of observation-time repair. Sparse-expire still renews one key due,
sweeps, and reinserts it. Both count complete three-call cycles. Strong eager
controls coalesce internal deletion repair under the existing guard.

Then retain the actual C4 ELF and inspect its optimized paths. Run a separate
predeclared tail matrix: all seven modes, 65,536 keys, read/renew-extend/
sparse-expire/stale-expire, three repetitions, 100,000 timed actions for
ordinary paths and 5,000 for complete sweep cycles (84 rows). Time every action;
P99.9 of 5,000 cycles has only five nominal tail observations per run and is
merely descriptive. Do not pool repetitions. Only after internal runs finish,
run the external matrix serially: Baseline/Packed/inline-lazy/side-lazy/Kevy/
Valkey, read/mixed50, 1/4 workers, three repetitions = 72 throughput and 72
separate all-operation latency runs. Ordinary native throughput uses 5M
operations per worker, Valkey 200k with its declared shorter trace prefix;
latency uses 100k per worker for every engine. Use the first N supplied logical
CPUs as the whole N-worker budget, including Valkey server.

## Theory and latest inputs

CERTIFICATE_REPAIR.md characterizes legal common repair commands on each
observation fiber. It relates exact I cache repair, Q compatible representation
families, conservative TTL gates and P support/lifetime boundaries without
identifying their distinct authorities. A nonempty intersection proves
existence, not an efficient finder. The sharper lazy precision bound and
clipped-time counterexample are explicit. Known-empty refinements and a 512B
tile are proved/proposed only and are not implemented or measured.

Latest primary source proofs read: I b3e9a725, P 952fc563, Q e3044069.
New data comments I f069b7c3 and P 5216c659 are observed and being reviewed;
SOURCE_SNAPSHOT.json separates source, data and review scope. P now has actual
delayed owned return: older C1 limitations must not be presented as current.
FnOnce delta rebasing under key locks alone is unsound with unlocked readers
and TTL crossing; see visibility-review.md for the explicit counterexample.

## Remaining hard limits

Formal #35 admission remains blocked: hardware PMU returns ENOENT; physical
reservation and topology are unverified. Guest timing is exploratory. Explicit
external client/server endpoint CPU/RSS/PSS are scoped endpoints, not memory
peaks. No real-device power-loss experiment, persistent performance win, full
native API equivalence to Valkey, or globally original algorithm is claimed.
Final reporting, independent claim/data audit and a draft review PR follow all
matrices. Only root publishes; do not merge main. Do not claim unattended
background research after handing control back.
