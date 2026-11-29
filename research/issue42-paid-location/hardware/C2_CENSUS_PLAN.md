# C2 native lifetime and allocation plan

This is a new lifetime campaign, separate from C1 and the C2 native/external
steady-state matrices. The objective is the lowest complete cost under the
declared native semantics. Algorithmic originality is not an acceptance gate.

## Fixed population and separate binaries

The five engines are `baseline`, strengthened `box`, strengthened `arena`,
`direct` (direct-native four-slot H4), and `grouped-swiss` (target 64). All use
deterministic DefaultHasher, exact u64 keys, 16 shard guards, zero requested
initial capacity, and the same non-Clone native lifetime wrapper.

| Shape | Initial N | Inserted total | Payload |
| --- | ---: | ---: | --- |
| scalar | 4,096 | 8,192 | u64 |
| scalar | 65,536 | 131,072 | u64 |
| owned64 | 4,096 | 8,192 | Vec owning 64 initialized bytes |
| owned64 | 65,536 | 131,072 | Vec owning 64 initialized bytes |
| inline4096 | 4,096 | 8,192 | Native inline array of 4,096 initialized bytes |

There are **25 engine/shape/size configurations**. The plain System release
binary runs three complete shuffled repeats: **75 rows**. The separately built
`glibc-usable` binary runs one complete repeat: **25 rows**. They use different
target directories, output directories, ELF hashes and manifests. The counted
pass observes allocation/lifetime accounting; its times cannot establish speed.
No old experiment or old smoke matrix is replayed by this runner.

The order of each repeat is shuffled once with seed `4220261201 + repetition`,
and the complete order is recorded before the first invocation. Each process is
restricted to one allowed logical CPU. This is not exclusive physical admission.

## Complete paid lifetime

Every process emits all six phases. No phase is dropped from aggregate rows.

| Phase | Operation count | Live native values afterward |
| --- | ---: | ---: |
| No-store process baseline | 0 | 0 |
| Construct empty Store | 1 | 0 |
| Insert first N distinct objects | N | N |
| Insert another N distinct objects, including capacity growth | N | 2N |
| Remove all 2N keys and destroy every returned object | 2N | 0 |
| Drop the empty Store and its retained allocations | 1 | 0 |

Construction and growth are actual zero-capacity Store paths. They are not
amortized into an assumed steady-state capacity. The wrapper adds a u64 identity
and the same constructor/Drop atomics to both binaries; its actual type sizes
are recorded. Timing comparisons therefore apply to this native lifetime trace,
not to an unwrapped scalar microbenchmark.

The runner recomputes phase operations, resident counts, every phase's before/
after object counts, declared sample counts and identity checksums, and the
checksum of all removed identities. Every object must be constructed once and
dropped once, without destruction during either insert phase. Rust checks full
payload contents at the five declared insertion-endpoint sample keys and checks
every removed identity. This is sample payload validation, not a complete scan
of every payload byte at every endpoint.

Procfs endpoint reads, sample validation, public capacity inspection and JSON
serialization are outside the action's wall/process CPU and allocator intervals.
Both clocks retain their fixed bracketing overhead. The wrapper preserves
whole-process wait4 and sampled resource observations separately. Short-phase
clock overhead is not subtracted.

## Allocation and retention interpretation

The counted pass records actual Rust GlobalAlloc alloc, zeroed-alloc, realloc
and dealloc calls. The first two are separate counters. Requested live-byte
conservation, cumulative-counter monotonicity, interval peak resets/endpoints,
GNU usable/requested inequalities and allocation failures are checked for each
phase. The runner records final requested and usable live bytes minus that
process's no-store baseline. A residual is retained as an observation; it is
not removed or forced to zero by the validator.

Requested live/peak blocks, GNU usable live/peak blocks, reported container
capacities, and RSS/PSS are different quantities. The GlobalAlloc wrapper does
not expose allocator-internal realloc overlap, direct libc allocations or
retained freed pages. Procfs RSS high water covers process lifetime; RSS/PSS
endpoints are not exact phase peaks. The GNU usable diagnostic is limited to
the declared un-interposed Linux GNU System allocator premise.

Direct-native exposes Vec capacities and element layouts. Grouped-swiss's
`physical_cells` means logical groups; `cell_capacity` sums HashTable insertion
capacities; `cell_capacity_bytes` sums `HashTable::allocation_size()` requested
table bytes. This is not insertion capacity multiplied by Record size. Removal
can affect insertion capacity through tombstones without freeing backing bytes.
The runner checks retained byte/group/auxiliary capacity for both controls, and
direct-native's unchanged Vec capacity. Other engines keep unavailable physical
capacity fields null; their measured allocator retention remains available.

## Source admission, execution and evidence

`census_matrix.py` requires all measured source paths committed before building.
It uses exact Rust **1.100.0**, Edition **2024**, locked offline release builds,
and records compiler output, build command/output and relevant build environment.
It binds root source, research engines, census source/Cargo files, shared resource
code, this plan, the runner and the inherited observation wrapper. The actual ELF,
runner, argv, source hashes, order and feature mode are recorded in each manifest.

Every process runs through `research/round5-integrated/hardware/run_observed.py`
and its shared serialized timing lock. The wrapper checks each expected source
hash and actual ELF before and after execution. The runner compares those hashes
to the committed campaign snapshot and checks its wrapper hash. Final verification
rehashes source/ELF/runner and records the aggregate JSONL hash. This binds actual
measured artifacts; a filename alone is insufficient.

Use separate empty output and receipt directories. All phase aggregates,
resource observations, binding fields, command/exit status and validation results
are retained. Any process, schema, arithmetic or binding failure is written before
the runner stops. Failed or slow observations are not replaced with retries.
An incomplete campaign has no successful final verification receipt. Build
failures retain their separate build receipt.

Example commands, to be started only by the coordinating operator after source
freeze and the other timing work finishes:

```sh
python3 research/issue42-paid-location/hardware/census_matrix.py \
  --mode plain --cpus 0 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --output research/issue42-paid-location/hardware/results/c2-census-plain \
  --scratch /tmp/issue42-census-plain-receipts

python3 research/issue42-paid-location/hardware/census_matrix.py \
  --mode counted --cpus 0 \
  --cargo-home /workspace/scratch/f24e11454917/toolchain/cargo \
  --output research/issue42-paid-location/hardware/results/c2-census-counted \
  --scratch /tmp/issue42-census-counted-receipts
```

Author semantic receipts and the independent `audit/C2_CENSUS_REVIEW.md` source
review are separate evidence. This plan does not claim an independent numerical
audit of unrun campaigns. All results still require independent arithmetic/
source/ELF review. The phase totals do not estimate P95/P99/P99.9. #35 physical
host/PMU admission remains blocked; no hardware instruction or cache-traffic
claim follows from these observations.
