# Round-five complete-map experiment contract

## Purpose and exact comparison

The first source snapshot measures five monomorphized sequential maps:

| JSON label | Meaning |
| --- | --- |
| `joint` | Restricted local placement, move eligibility obtained from maintained header tags |
| `node_role` | Same placement rule and header layout, move eligibility obtained by reading cached native-node hashes |
| `free_eager` | Unrestricted local placement with fifteen filter bits, replenished when capacity changes |
| `free_window` | Unrestricted local placement with a retained fifteen-bit future-route window |
| `swiss_node` | `hashbrown 0.17.2` `HashTable<Box<Node<K,V>>>` with the same cached hash, native key/value and node layout |

All use the crate's same `FastBuild`, exact-key equality and no-Clone
32-byte value type. Swiss replaces an existing value in its Box without a new
allocation. A new node is allocated only for an absent key. It reuses the
same cached full hash during its own resizes. The timed inner loops have
statically dispatched map calls; dispatch occurs once for each complete map
run.

Swiss's node includes the candidate's `next` link to hold native geometry
fixed, although Swiss does not need it. This is an explicit causal control,
not proof that no more compact equally stable Swiss node is possible. The
second source snapshot adds `swiss_lean`, whose cached-hash/native-value
node omits that unused word. Both Swiss controls preserve the same stable
native value semantics. The current evidence supports the implementations
and layouts named in its manifests.

The prototype's exceptional collision/overflow path is part of every timed
API call. It is not omitted from the complete-map measurements. The map's
nominal capacity and actual main/overflow occupancy are reported separately.

## Inputs and phases

Each live key is generated from a unique integer identifier using a bijective
u64 mixer. `bytes64` and `bytes256` store the mixed identifier in the final
eight bytes of a separately allocated byte vector with an otherwise common
prefix. Hit and miss universes are disjoint by construction. This controlled
uniform trace is not a statement about an adversarial workload.

The live-key query array and a seeded shuffled order are built outside the
timing interval. Values contain a `next` index forming one cycle through all
live entries in that shuffled order. Read counts are rounded up to complete
passes through the whole live set. Every read set receives the same untimed
complete hit warmup. Structural footprint accounting is performed before
that warmup, not between timed read phases.

| Scenario | Timed operation and result validation |
| --- | --- |
| `hit` | Independent shuffled successful lookups; sum of native value fields checked |
| `miss` | Independent shuffled queries from the disjoint universe; every answer must be absent |
| `dependent` | Next query index is loaded from the preceding returned native value; full cycle checksum and return-to-start checked |
| `churn` | One remove plus one insertion of a never-previously-used key per measured pair; live cardinality remains fixed |
| `grow` | Insert all keys from zero requested capacity, including all internal resizing; owner/key construction is staged before timing |
| `grown_hit`, `grown_miss`, `grown_dependent` | The same read contracts applied to the table actually produced by `grow` |
| `split` | On a freshly preallocated table with `n` residents, one `reserve(n)` call forces expansion; record `ops=1`, unit `reserve_call` |
| `split_hit`, `split_miss`, `split_dependent` | The same read contracts after that single expansion |
| `reserved_build` | Construct `M::new(n)` and insert all `n` staged key/value pairs inside the clock; unit `insert_including_reservation` |

The churn trace allocates incoming owned keys and query material outside the
timed interval. Native node allocation/free and native value destruction
occur inside the measured remove/insert API path. The first pass removes the
initial shuffled set; later passes remove each preceding pass's replacement.
The final full set, length, identities and map invariant are checked outside
timing. It is a sustained new-key history, not repeatedly replacing one hot
key. A churn row's unit is `delete_insert_pair`; dividing by two would change
the declared operation and must be labeled explicitly.

`grow` includes map node allocation and all metadata/owner migration, but not
construction of the already-owned incoming key vectors. After growth the
query tests expose the retained window's actual remaining filter strength.
The initial reserved-table reads start with the full window and cannot alone
test the growth hypothesis.

In the third source snapshot, `reserved_build` times the initial directory
reservation and all native-node allocations as well as representation
maintenance. Input owned keys/values are prepared outside that clock. The
first batch includes reservation; later batches insert into that reserved
map. Its resulting map then serves the ordinary read and churn phases.
When this scenario is absent, the original untimed initial construction is
preserved. Final destruction of the map is outside the build timer. C2's
split suite did not request this phase, so C2 does not price initial
preallocated construction.

The single-split experiment charges allocation, initializing the new
directory, routing and transferring all main owners, overflow handling and
old-directory destruction within `reserve`. Sixteen sampled native-value
addresses must survive the reserve unchanged. No additional full native
traversal is done immediately before the event in the timing process. A
split row's `ns_per_op` is the entire reserve-call duration; normalization
by resident count must be explicitly labeled `ns/resident`. Its one batch
does not define a latency distribution.

Constant full-hash collisions, panic behavior, deletion/reinsertion edge
cases, owner address stability and exact destructor counts belong to the
correctness suite. This first throughput campaign does not claim timings for
those adversarial cases. It also does not implement a dependent all-miss
microbenchmark, TTL, concurrent publication or persistence.

## Timing and counters

The timed instantiations use `COUNT=false`. After every timing process in a
campaign has completed, the runner launches separate `COUNT=true` census
processes with the same declared trace. Census snapshots contain cumulative
debug-form counters, footprints, occupancy and remaining tag bits before and
after phases. They are not mixed into the wall-time rows. Differences between
the named cumulative snapshots, rather than a raw cumulative count divided
by one timed phase's operations, identify phase work.

The second source snapshot adds separate `query_census` rows. For every hit
and every disjoint miss in the declared trace, it counts candidate native
objects that require cached-hash/full-key examination. Main and spill counts
are separate. Projection maps use the diagnostic `probe_cost` traversal;
Swiss counts calls to the exact-equality closure of `HashTable::find`.
Production timed `get` has no added counters. Query census phases are
`reserved`, `grown` when requested, and both `before_split` and `after_split`
for a split. These are algorithmic candidate counts, not measured cache
misses, physical line transfers or processor instructions. A native node
may be resident in cache or examined repeatedly.

Each timing batch is measured with `Instant`; total elapsed time additionally
includes the per-batch bookkeeping. The raw row records total elapsed
nanoseconds, actual operations and average nanoseconds per declared operation.
It also retains P50/P95/P99/P99.9 of **batch-average** nanoseconds per operation.
These are not individual-request service latency percentiles. The complete
per-batch array is discarded to keep evidence compact; the source-bound
runner validates their order and finiteness, not their unarchived individual
samples. The report's reproducible primary summaries are medians and ranges
over all retained complete-run averages.

Requested allocation reporting is explicit:

- `directory_bytes`: the structure's directory allocation.
- `node_bytes`: live native node object sizes, including fields and type
  padding; no allocator overhead is inferred.
- `key_heap_bytes`: live owned vector backing bytes for long keys, zero for
  u64 keys. Query/trace arrays are not map-owned bytes.
- `main_records` and `overflow_records`: actual endpoint occupancy; their sum
  must equal the declared live count.
- `tag_bits_remaining`: the free-family filter window strength. For `joint`
  and `node_role` it reports twelve dedicated fingerprint bits; comparing
  their four role classes also supplies two independent hash bits, so the
  entire tag has fourteen bits of joint discrimination under the uniform
  model. Swiss reports zero as not applicable, not zero filtering.
- `hidden_active`: whether the extra first-split routing bit is still
  represented. This is not an extra bit used by normal query filtering.

RSS/PSS, allocator-retained memory and peak temporary rehash allocation are
not measured by these fields. No cache-miss, retired-instruction or coherence
counter is synthesized from layout counts.

## Frozen runner and acceptance

`runner.py` requires an exact committed SHA and a new campaign name. It
checks every Rust/TOML/lock source and the runner itself against that commit,
builds with Rust **1.100.0**, records the compiler, flags and binary hash, and
runs on one permitted logical CPU. It rechecks source and binary identity
after each process. Report/proof edits outside the bound source set are not
substituted for a new measured implementation.

The five selected controls rotate before each round. Five completed rounds
give every control every ordinal position once at each size. This controls
positional drift but does not establish allocator independence or hardware
exclusivity. Raw rows, stderr and run receipts remain even when a process
fails; an incomplete or invalid run is marked unaccepted. A campaign name is
never reused to overwrite prior evidence.

The second snapshot's `--controls split` selects six controls and therefore
uses six balanced rounds: `free_eager`, `free_window`, `pointer_window`,
`explicit_window`, `swiss_node`, and `swiss_lean`. `pointer_window` maintains
one next-split bit per main owner through the inherited quartet permutation
family. `explicit_window` stores that same bit in the existing spare header
word and keeps unrestricted owner placement. Both retain fifteen explicit
query bits across their first split; their tile allocations remain equal.
The packed control is compulsory because one bit per owner fits without
adding a cache line.

A zero-capacity growth trace alone cannot isolate that implicit encoding:
it spends the extra bit at the first small expansion. A retained-window
control could read the few initial native hashes, begin its window one bit
later and reproduce subsequent filter strength. The preallocated `split`
trace instead consumes the extra bit over the whole live set and measures
the native-read/decoder tradeoff directly. Its companion churn phase pays
for ongoing permutation maintenance before that split.

The third snapshot's `--controls compiled` uses five controls:
`free_eager`, the original `pointer_window`, `pointer_compiled`,
`explicit_window` and `swiss_lean`. The compiled variant keeps the identical
quartet family and successor policy while replacing its generic finder with
static compiled tables. Its tables occupy 2,538 raw read-only bytes shared
by maps; these are not per-tile heap bytes, nor a measurement of instruction
cache traffic. The naive inherited family table has 316 raw bytes. Both
controllers' runtime work is inside the timed build/churn/split paths.

All projection variants in that source also drain old tiles in place during
rebuild. Actual R2 binary inspection found aggregate stack staging and a
312-byte `memcpy` in its owned-iterator reserve loop. The new source removes
that specific implementation artifact uniformly; cross-source results must
be labeled as such, and the old R2 measurements remain intact. See
`review/R2_BINARY_REVIEW.md` for the actual binary identity and the boundary
between static instructions and runtime cost.

The acceptance pass checks the complete size/round/implementation/scenario
Cartesian product, duplicates, selected-order rotation, operation units,
checksum equality within and across maps, main-plus-overflow accounting,
batch count and elapsed-time division. It independently computes all reported
medians/ranges from the accepted raw complete-run rows.

Planned first matrices are:

| Suite | Keys and sizes | Rounds and requested operations |
| --- | --- | --- |
| `small` | u64, 256 / 16,384 / 262,144 live entries | Five rounds; 262,144 read/churn operations |
| `large` | u64, 2,097,152 live entries | Five rounds; 2,097,152 read/churn operations |
| `long` | 64-byte and 256-byte vector keys, 16,384 live entries | Five rounds; 32,768 read/churn operations |
| `smoke` | u64 and 64-byte vector keys, 256 entries | One round; validation only, never performance evidence |
| `split` with `--controls split` | u64, 16,384 / 262,144 / 1,048,576 entries | Six rounds; 1,048,576 read/churn operations, one whole-table reserve per round |
| `compiled` with `--controls compiled` | u64, 16,384 / 262,144 entries | Five rounds; 262,144 read/churn operations; complete reserved build and one whole-table reserve |

`grow` always performs exactly the live-count number of insertions. Batch
size is 256 except the smoke's 64. The manifests, not this planning table,
establish which runs actually completed and were accepted.

Example invocation after a source checkpoint is committed:

```sh
python3 research/identity-projection-round5/measurement/runner.py \
  --name c1-native-small --source EXACT_FULL_SHA \
  --suite small --target native --cpu ALLOWED_LOGICAL_CPU
```

`--target native` uses the same `-C target-cpu=native` for all controls. The
default-target build is a separate named campaign if needed to investigate
a concrete code-generation question. Logical affinity is not physical-host
reservation. The shared-guest results are exploratory evidence for the next
mathematical/representation decision, not the blocked formal-hardware gate
tracked by Issue #35.
