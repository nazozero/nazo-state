# C3 independent measurement review

## Status and frozen source

The source-contract review, independent numerical re-computation, actual
binary hash verification, and inspection of the C3 complete-map executable
are complete. No new timing, build, or correctness campaign was run for this
review. This is an internal second-agent audit, not external independent
publication review or approval to merge.

Authorship disclosure: reviewer `/root/prior_art_controls` also contributed
the measured `bench.rs` harness, `measurement/runner.py`, control design and
prior-art review. The separate audit script checks their archived output
with independently written calculations, but this is not an
authorship-independent validation of the harness. The JSON receipt records
that participation explicitly. No individual-request service-tail
distribution is available or claimed.

Frozen R3 source: `e3044069ffa13af9d0ee42740cb25db460f3d146`.
The measured implementations and runners are immutable at that commit;
this review document is a later interpretation, not a source replacement.

## Complete-map matrix and attribution

The declared `compiled` suite selects `free_eager`, `pointer_window`,
`pointer_compiled`, `explicit_window`, and `swiss_lean`, with five cyclically
balanced rounds at 16,384 and 262,144 native records. Its nine phases are
reserved construction, independent hit, independent miss, dependent hit,
churn, one reserve event, and three reads after that reserve. The expected
timing matrix therefore contains 2 × 5 × 5 × 9 = **450 rows**.

`reserved_build` includes initial directory construction/reservation and all
native-node allocations and inserts. Incoming owned keys/values are staged
outside the clock. It supplies the resulting initial read/churn map. This
closes C2's omission of the cost of constructing its initially reserved map.
The separate split map is still constructed outside the split clock, which
then charges the complete single `reserve(n)` call. The split unit is one
reserve call; division by resident count is a derived amortized quantity.

The naive and compiled pointer modes use the same physical family and
successor policy. Their comparison can expose controller implementation
cost, whereas a comparison with the explicit-bit mode additionally changes
the representation and repair policy. The common old-tile iterator fix is
present in every projection mode in R3. Differences from R2 cannot be
attributed exclusively to the compiled controller or exclusively to that
common fix. R2 remains attached to its original source and binary.

## Local three-bit runner: read-only contract review

Reviewed `measurement/run_local.py` against the actual benchmark in
`theory/permutation_window.rs`, without executing either benchmark.

| Property | Source contract and review finding |
| --- | --- |
| Matrix | 128 and 4,096 tiles; six rounds; `permutation3` and `grouped40`; build, decode, churn: **72 timing rows** |
| Order | Each round runs all three phases for one structure, then the other; structure order reverses each round, giving each three first positions |
| Build denominator | `24 × tiles` inserted native records; includes the tile vector, native allocations and local maintenance |
| Decode denominator | `32 × 24 × tiles` routed records; 32 repeated complete passes over already built tables |
| Churn denominator | `2 × 24 × tiles` delete/insert pairs; each pair removes a resident and re-inserts its serial with an independently supplied future class |
| Memory | Each native object is 64 bytes; each local tile is 256 aligned bytes. The object size does not establish cache-line alignment of each native allocation |
| Source identity | Exact requested HEAD and byte equality against that commit for the self-contained Rust source, this runner and its imported `runner.py` helpers |
| Build identity | Rust 1.100.0, Edition 2024, optimized native target, one codegen unit and thin LTO; actual binary SHA-256 retained after build |
| Run identity | Logical CPU membership checked; pinned command, raw stdout/stderr and hashes retained; source and binary rechecked after each process |
| Acceptance | An oracle process must report passed; timing rows must match the exact ordered matrix, units, denominators, finite positive elapsed values and semantic checksums |
| Aggregation | All six round values, median, minimum and maximum are retained for each size/structure/phase |

The Rust source is self-contained apart from the standard library, so these
source bindings cover the local implementation and runner helper code. The
destination must not already exist; the runner records failures instead of
overwriting a previously named accepted experiment.

Build and churn digests must agree across structures and rounds. Decode
digests intentionally contain native allocation addresses, so demanding
cross-process or cross-structure equality would be incorrect. Both controls
undergo exact per-record class, serial, opaque tag, native payload and unique
ownership validation before decode and after churn. The repeated decode loop
uses the same tested `future_by_slot` functions, consumes both pointer words
and class labels, and has no native-field read in its source-level contract.
Its separately reported digest makes the computed output observable.

## Limits that must accompany local results

This is a local representation experiment at full endpoint occupancy. Build
passes through smaller populations; churn alternates between 24 and 23
owners in a tile, and preserves the serial key while changing an independent
class attribute. It does not establish a deterministic-hash dictionary churn
result. The local measured lookup is a common scalar tag search followed by
exact native serial verification. No SIMD query-throughput, negative-query,
global directory, exceptional overflow or concurrent publication result is
measured by this fixture.

Decode measures repeated routing passes, not complete resize allocation,
destination placement, tag maintenance or release of an old directory. Its
unit is a routed record, not a lookup or service-latency sample. The native
object field payload is not read by that source loop, but actual processor
load, cache and coherence counts remain unmeasured. Final destruction is
outside the three timers; the native destruction and allocation inside each
churn pair are included.

The packed 40-bit count control is substantially stronger than a naive
72-bit explicit label vector, but does not exhaust existing alternatives.
The primary Prefix Filter pocket-dictionary construction supplies a
32-bit unary count-header control for eight classes and at most 24 owners;
its complete exact-native adaptation is not timed here. See
`GROUPED_QUOTIENT_PRIOR_ART.md`. No novelty or global performance claim can
be based on the comparison against permutation encoding alone.

All C3 timing remains exploratory shared-guest wall time. Balanced order and
logical CPU affinity do not establish exclusive physical resources. Source
events, object sizes and assembly instructions are not retired PMU counts.

## Independent re-computation receipt

`audit_c2_c3.py` is a separate standard-library audit, not an invocation of
either campaign runner's acceptance functions. It reads saved artifacts and
the actual detached-checkout executables; it never launches them. Run it from
the repository with `python3 research/identity-projection-round5/review/audit_c2_c3.py`.
The resulting compact receipt is `C3_MEASUREMENT_REVIEW.json`.

| Accepted campaign | Timing rows | Structural/query census rows | Summary cells recomputed |
| --- | ---: | ---: | ---: |
| C2 complete map | 864 | 162 | 144 |
| C3 complete map | 450 | 90 | 90 |
| C3 local three-bit representation | 72 | Separate oracle JSON | 12 |
| **Audit total** | **1,386** | **252** | **246** |

All complete ordered timing matrices match the declared sizes, round
rotations, controls and phases. Every operation denominator, unit, batch
count, elapsed-time division, endpoint record count and cross-control/round
semantic checksum passes. Every saved summary's complete round array,
median, minimum and maximum equals a fresh calculation from raw rows.
The census matrices are complete; every hit/miss sweep covers exactly the
declared number of keys, and read sweeps leave structural counters unchanged.

All twenty per-manifest source bindings match both `git show <commit>:<path>`
and the corresponding detached checkout. All twelve stdout/stderr hashes
and all three summary hashes match their manifests. The root checkout's
copied raw files also agree with the measured-checkout copies. Independently
computed hashes of the **actual executables** are:

| Executable | SHA-256 |
| --- | --- |
| R2 complete map | `8d359e6494ad14e46be5233841f86466422c8dc496eead7ab0bae6f62ffed5ed` |
| R3 complete map | `6ee2b541d75036546973dd0843673d88a7829efbb321baecab760634dbedb970` |
| R3 local fixture | `686ec5ff026434d7ec8594d7513f48c8a1ed685d862bfc348a562f3719c95127` |

The receipt retains selected round cells, nonzero phase-counter differences,
post-split candidate counts and the local oracle. The original artifacts
remain the complete data; no unfavorable round was removed. Unarchived
individual batch samples cannot be reconstructed from their quantiles.

## C2: avoiding native hash reads did not make the reference decoder cheap

For n=262,144, pointer and explicit controls both route 261,198 main owners
from the projection and read 946 native hashes from overflow. The reference
pointer controller reports 71,202 nonempty-quartet decode events during the
single split. Its median complete reserve call is 9.542 ms
[9.131, 9.835], versus explicit's 3.431 ms [3.335, 4.465]. These correspond
to 36.399 and 13.087 ns per resident, respectively; they are not individual
request latency samples.

The same source's full churn medians are 800.894 ns/pair [775.298, 853.877]
for pointer and 70.247 [67.713, 71.735] for explicit. At 16,384 and 1,048,576
residents the reference pointer also has much greater churn cost. This is
evidence about the implemented generic controller and whole operation,
not an impossibility proof for a closed implicit family. C3 specifically
tests whether compiling that same controller changes the conclusion.

C2 also makes the retained-window filtering tradeoff visible without
timing inference. At n=262,144 its post-split negative sweep examines
123 main candidates, compared with 68 for eager/pointer/explicit;
its tag window has fourteen bits instead of fifteen. Lean Swiss examines
8,385 candidate native objects on the same miss universe. These logical
candidate counts are not cache misses, and they do not alone determine
elapsed lookup cost.

## C3: compiled controller improvement and the complete-path limit

The following values are whole-round medians and [minimum, maximum], all
five rounds retained. The larger complete-map case has n=262,144:

| Control | Reserved build, ns/insert | Churn, ns/delete+insert pair | Entire reserve call, ms |
| --- | ---: | ---: | ---: |
| free_eager | 44.612 [42.510, 103.618] | 92.356 [88.046, 97.183] | 6.571 [5.669, 9.309] |
| pointer_window | 311.896 [305.256, 339.626] | 868.955 [858.631, 988.343] | 10.654 [9.754, 11.727] |
| pointer_compiled | 94.183 [86.447, 168.967] | 278.932 [272.230, 306.875] | 4.718 [4.228, 6.058] |
| explicit_window | 46.124 [45.276, 58.542] | 92.650 [82.802, 98.888] | 4.053 [3.928, 4.814] |
| swiss_lean | 40.354 [32.123, 49.904] | 83.410 [74.021, 119.827] | 3.419 [3.022, 4.019] |

Compilation materially improves the implemented pointer controller. At
16,384 residents it likewise lowers build/churn/split medians from
295.475 ns/insert, 760.586 ns/pair and 0.535 ms to 68.323 ns/insert,
121.647 ns/pair and 0.228 ms. The explicit control at that size reports
25.991 ns/insert, 34.307 ns/pair and 0.207 ms, while lean Swiss reports
16.784 ns/insert, 37.917 ns/pair and 0.105 ms.

The compiled candidate therefore survives the objection that the initial
79-row search was an unfairly weak implementation, but it does not produce
a complete-map win against these stronger controls. At n=262,144 every
compiled build and churn round is slower than every explicit round; every
compiled build, churn and split round is slower than every lean-Swiss round
in this particular campaign. This is a statement about these observed
ranges, not a general ranking across machines or workloads. The compiled
split median is lower than eager's, but their ranges overlap and build/churn
remain more expensive.

### Structural work and allocator-address qualification

For n=262,144 the separate C3 phase differences are:

| Control | Split native hash reads | Split projected main routes | Split quartet decodes | Churn old-owner repair transfers | Churn spill promotions |
| --- | ---: | ---: | ---: | ---: | ---: |
| free_eager | 262,144 | 0 | 0 | 0 | 9,903 |
| pointer_window | 946 | 261,198 | 71,202 | 545,826 | 9,903 |
| pointer_compiled | 946 | 261,198 | 71,202 | 547,390 | 9,903 |
| explicit_window | 946 | 261,198 | 0 | 0 | 9,903 |

These churn differences subtract `after_reads` from `after_churn`; split
differences subtract `before_split` from `after_split`. Build work is not
silently included in the churn denominator. `moved_owners` and
`pointer_moves` count the same repair transfers for pointer modes and must
not be added together. Promoted old owners are recorded separately.
Neither a zero repair counter nor this table omits the physical work of
initial owner placement, unlinking, all-owner capacity migration or
descriptor stores; those are different event classes.

The two pointer modes have the same 524,437 churn decoder events here,
but their repair counts differ because separate allocator runs provide
different concrete native addresses. The proof/test contract is identical
selected plans **given the same concrete normalized state and request**.
It does not imply identical physical trajectories across independently
allocated benchmark runs. At n=16,384 the corresponding repair counts are
561,828 versus 561,700, again with equal decoder-event counts.

All four projection controls examine exactly 68 main candidates and zero
spill candidates in the post-split miss census of 262,144 queries. That
is about 0.000259 main candidate examinations per absent query, not a
measured miss rate. Their elapsed post-split query differences cannot be
explained by one control having fewer such candidates. Query cost still
includes input hashing, header selection and SIMD work, owner/native
dependencies where needed, exceptional-path exclusion and machine state.

The requested initial directory/node footprints are 4 MiB/14 MiB for each
tile control and 4.5 MiB plus 16 bytes/12 MiB for lean Swiss. Nominal
capacities are 294,912 and 458,752 respectively. This is a matched semantic
and requested-capacity API comparison, not an equal-physical-byte-budget
experiment. Allocator size classes, overhead and resident memory remain
outside these requested-size figures.

## Local three-bit result: a constructor limit, not a family lower bound

For 4,096 tiles / 98,304 native records, all six round values give:

| Representation | Build, ns/insert | Decode, ns/routed record | Churn, ns/delete+insert pair |
| --- | ---: | ---: | ---: |
| permutation3 | 804.474 [776.400, 908.922] | 10.905 [9.803, 12.117] | 3,782.644 [3,645.954, 4,029.843] |
| grouped40 | 51.842 [41.344, 81.314] | 1.446 [1.286, 1.747] | 47.554 [44.270, 53.177] |

The 128-tile case has the same large observed separation in every phase.
The accepted oracle reports 125,672 enumerated injections, 72 capacity
models and 100,008 prefix-count vectors. Its 20,000-operation native trace
observes at most 23 changed permutation survivors and 29 physical survivor
transfers, with 19,903 operations exceeding two changed survivors. The
grouped trace observes insertion/deletion maxima of seven/eight transfers.
Native construction and destruction totals agree for each representation.

This evidence rejects the usefulness of this canonical whole-tile
re-encoding implementation relative to the grouped control on this fixture.
It leaves the capacity theorem intact and does not establish that every
three-bit implicit family must have this cost. Neither class-interval query
filtering nor a full grouped exact dictionary was timed. The unary count
prior-art control and complete global path remain requirements for any
future stronger claim.

## Actual R3 executable and report cross-check

`R3_BINARY_REVIEW.md` / `.json` and `R3_SELECTED.asm` inspect the actual
accepted complete-map ELF. All seven `u64` `COUNT=false` reserve symbols
lose the R2 312-byte staging `memcpy` pattern; their owner drain works in
the old directory. The compiled decoder uses pointer ranks and an indexed
table. Projected main routes avoid the native-hash dependency while
exceptional/refinement paths retain it. Actual query comparison uses
128-bit plus 256-bit memory operands, and lean Swiss retains its vectorized
control-byte path. No dynamic copy-byte count or cycle saving is inferred.

The Chinese report's §4–5 values, units, amortized split divisions, native
candidate counts, requested footprints and final evidence totals were
cross-checked against these raw calculations. Across C1/C2/C3, complete-map
timing totals 2,514 rows and census totals 402 rows; the 72 local timing rows
remain a separate experiment class. Source intrinsic counts must continue
to be distinguished from emitted instructions and physical cache traffic.
