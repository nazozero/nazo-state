# Hardware feedback log

This log distinguishes a mathematical result from a local kernel timing and a
complete dictionary timing. All values below are exploratory guest wall time,
using exact Rust 1.100.0 and Edition 2024, with the same optimizer per control.

## C3: first corrected CPU experiment

The source is fixed at `01fcd51f4ba5439d2ee532cbad2cbc0be26fcf3a`.
`results/c3-runs.json` binds binaries, commands and compact raw CSVs.
The earlier C2 generic timings are historical, because independent review found
the cyclic-miss nontermination counterexample; C3 reruns the entire small matrix.

### Local decoder improvement

| Same physical cell workload | Parent implementation, ns/op | Compiled/lazy implementation, ns/op |
| --- | ---: | ---: |
| 64-cell full home decoding | 31.873 | 9.196 |
| 64-cell exact successful lookup | 37.077 | 13.980 |
| 64-cell missing residue | 34.204 | 6.307 |
| 16,384-cell full home decoding | 50.682 | 13.760 |
| 16,384-cell exact successful lookup | 53.130 | 21.249 |

These are medians of three rotated rounds. Pointee allocation, global routing
and full-Key hashing are absent from this local kernel. In the missing-residue
case the lazy *parent* is already 6.209 ns/op: avoiding irrelevant decoding, not
a new decode formula, explains most of that gain.

The compiled decoder occupies 23,328 bytes, and plans 3,160 bytes, shared by all
cells. This immutable footprint belongs in the L1 cost budget. Static C3
disassembly includes SSE instructions and fewer emitted instruction lines than
the legacy decoder. See `results/c3-codegen.json`; static disassembly is not a
measurement of retired instructions or cache misses.

### Full maps do not inherit that speedup automatically

Generic-Key maps must still hash/compare full keys, maintain overflow routes,
allocate owners and load V through a pointer. The stronger ResidueMap control
shows the omitted hash bit can simply be discarded in this fixture. Therefore
no generic-Key originality or performance claim follows from inline stop flags.

The exact-word tier puts the full logical u64 key in the cell and only V in its
Box. The omitted bit is necessary here. At n=262,144, the initial WordMap
medians are 107.563 ns/hit and 74.584 ns/dependent hit, versus 69.905 and 73.176
for boxed hashbrown. The first compiled decoder still costs too much on the
complete successful-lookup path. This is a measured reason to change its
representation, not a proof that implicit identity is inherently slower.

Several small runs show large between-round scheduling/cache variation. Retain
raw values and range summaries; small differences are not evidence of a stable
winner. Exact-word and generic map traces are separately specified, so their
absolute timings must not be spliced into one cross-tier ranking.

### Dependency sensitivity

The calibration uses the same 64-byte cell and full random permutation. At
512 MiB it measures 190.292 ns/load for dependent address chasing and 19.777
ns/load with independent addresses (three-round medians). This exposes the
importance of dependency depth and memory-level parallelism in this VM. It is
not a transferable DRAM latency constant, nor a PMU cache-miss count.

## C5: compact and query-local decoding, including a full large set

Source `374bf7acaf5e5fa81a69294442eda2a94e32c712` was frozen before all
measurements. `results/c5-runs.json` binds the five sequential subprocesses,
source gate, binaries, raw CSVs, affinity and whole-process CPU/context-switch
evidence. The large word run accesses all 8,388,608 resident keys per uniform
or dependent pass; it is not a small cached sample from a large allocation.

Median wall ns/op, three rotated rounds, 8,388,608 exact u64 keys:

| Scenario | First compiled orbit | Compact | Query-local | Full-key explicit | Boxed hashbrown |
| --- | ---: | ---: | ---: | ---: | ---: |
| Successful query | 374.750 | 344.239 | 285.981 | 282.450 | 287.707 |
| Negative query | 217.428 | 181.118 | 193.996 | 194.454 | 84.711 |
| Dependent successful query | 254.031 | 246.786 | 256.803 | 288.712 | 321.504 |
| Replace existing native value | 389.912 | 354.003 | 318.583 | 293.212 | 340.016 |
| Delete/reinsert | 327.860 | 324.051 | 329.235 | 221.322 | 226.949 |
| Grow after eight initial keys | 430.147 | 454.309 | 460.509 | 316.633 | 264.013 |

The query-local path reduces the successful-query median by about 24% against
the first compiled orbit in this run, but does not outperform the explicit
control reliably. The first, second and third orbit variants all retain
material mutation and negative-query costs. Compact tables reduce active
shared table bytes; their occupancy-dependent branch work can cost more.
At 16,384 local cells the compact full decoder median is 30.837 ns, versus
14.587 ns for the first compiled decoder. This rejects a blanket claim that
smaller tables are faster. At 64 local cells their ranges overlap heavily.

There is substantial between-round variation, including ordinary explicit
and Swiss controls. The large-run subprocess used 321.326 s user CPU and
18.484 s system CPU over 340.760 s wall time. Those aggregate numbers do not
explain each row's drift, establish isolation, or identify a hardware cause.
Do not discard inconvenient rounds or treat the median as a confidence bound.

### Equal outer-lock experiment

`results/contention.csv` contains 108 observations: three structures, two
distributions, two concurrency contracts, three thread counts and three
rounds. Workers used guest CPUs 1–8. The mixed contract uses the same outer
RwLock and exactly floor(operations/10) increments per worker; the immutable
contract shares an Arc without per-operation locking or mutation.

For uniform keys at eight threads, mixed-mode wall ns/op medians are
296.261 (first orbit), 273.944 (explicit) and 253.857 (boxed hashbrown).
The corresponding immutable read medians are 12.866, 7.191 and 6.337.
These are different semantics, so their ratio is not a lock-cost estimate.
The gap reinforces that a bounded single-line local transition does not
solve concurrent ownership and publication. Every final per-key increment
and immutable checksum was verified; no new native concurrency protocol is
claimed. Coarse CPU ticks and optional lock samples have their own caveats
in `measurement/CONTENTION.md`.

## C7: change the encoded information, then isolate its cost

Source `0c6057c428bca5b2f1287e94f9c40e40398bd5cd` replaces per-record
omitted-key-bit decoding with complete-key descriptors plus one regional
continuation certificate. It preserves stable native owners and the same
routing/capacity control. Its side-counter mode maintains identical encoded
layouts and update work but reads the side counter on a miss. The ordinary
explicit map is still required to price the complete representation.

`results/c7-runs.json` binds all 567 small rows and 150 large rows. At
8,388,608 keys, five selected structures rotate through five rounds so each
occupies every order position once. Median wall ns/op:

| Scenario | Query-local identity | Region certificate | Same layout, side read | Ordinary explicit | Boxed hashbrown |
| --- | ---: | ---: | ---: | ---: | ---: |
| Successful query | 283.210 | 272.129 | 276.650 | 271.980 | 253.135 |
| Negative query | 180.527 | 189.142 | 182.299 | 188.056 | 83.074 |
| Dependent successful query | 241.339 | 228.976 | 225.810 | 228.321 | 302.213 |
| Replace | 284.500 | 273.370 | 271.431 | 265.979 | 300.063 |
| Delete/reinsert | 312.603 | 226.942 | 234.777 | 204.458 | 215.589 |
| Grow after eight keys | 404.345 | 349.838 | 368.915 | 314.743 | 236.094 |

Relative to the query-local identity family, the new protocol removes much
of the churn penalty (about 27% lower median). It retains full keys without
a decoder table and has a proved closed local controller. Those are useful
results even though the complete dictionary still does not win overall.

The side-read control is decisive: embedding the certificate does not show
a consistent advantage. Its negative-query median is slightly worse than
the same-layout side control; ranges overlap. The full-word layouts have a
clear narrow dependent-read advantage over boxed Swiss in this run, but the
ordinary explicit layout has essentially the same benefit. It would be
incorrect to credit that benefit specifically to the implicit certificate.

Across all five rounds, certificate dependent reads range 212.35–240.04 ns,
while boxed Swiss ranges 283.50–411.32 ns. In contrast, certificate churn
ranges 210.25–312.08 ns and growth 339.71–460.70 ns. These observed ranges,
not a confidence interval, show why a single median cannot stand in for a
general advantage. Negative queries and growth remain serious weaknesses.

One concrete remaining implementation cost is certificate decoding: the
first getter constructs the complete four-owner occupancy and switches over
six admitted masks, although the mathematical family determines the bit from
only the first two owners and words. A focused subsequent experiment may
test that exact cheaper predicate without changing the physical family,
mutation plan, routing or owner layout. It must retain this getter and the
side-read control; no new whole-map claim follows from merely shortening it.

## C8: a smaller logical predicate is not automatically a faster full map

Source `5d33bd54772429db84bc8147a2b4e120637f46f1` retains the C7 getter and
adds the family-derived predicate using only the first two owners/words.
All mutation bodies and physical layouts are unchanged. Four cell tests and
31 library tests pass, including arbitrary inactive word contents and an
explicit same-layout/write-work comparison of the new and old paths.

Static wrappers are deliberately separated from complete inlined code:

| Target | Original static instructions / bytes | New static instructions / bytes |
| --- | ---: | ---: |
| Default x86-64 | 55 / 221 | 14 / 45 |
| target-cpu=native | 28 / 97 | 14 / 45 |

The original getter uses much shorter SIMD occupancy extraction with native
ISA features. Its 64-byte jump table remains; the new getter has no table.
These counts include all original wrapper blocks, including invalid-state
handling. They are not retired instructions, micro-ops, branch-miss rates,
or an instruction count for a lookup that was inlined into the benchmark.

Default-target large read results, five balanced rounds, ns/op medians:

| Scenario | Original certificate | Two-owner predicate | Same-layout side | Ordinary explicit | Boxed hashbrown |
| --- | ---: | ---: | ---: | ---: | ---: |
| Hit | 257.619 | 250.542 | 253.126 | 250.693 | 250.395 |
| Miss | 182.692 | 185.033 | 172.597 | 175.277 | 80.096 |
| Dependent hit | 209.610 | 215.698 | 209.136 | 213.133 | 293.560 |

The new predicate does not establish a general improvement, despite its
smaller standalone code. At n=262,144 its default-target negative-query
median improves from 65.971 to 57.158 ns, but the side control is 51.560 ns
and the large negative-query result does not reproduce that improvement.
Both sizes and every raw round are retained.

There is also an exact exposure limit in this particular preallocated trace:
416,073 crossed boundaries for 8,388,608 resident keys means an average of
416,073 / 8,388,608, approximately 0.0495998, logical certificate evaluations
per successful lookup when every resident key is queried once. At least
95.04002% of successful lookups never use the getter on their logical path.
This rules out attributing a large blanket successful-read gain merely to
the getter's standalone instruction count. It is not a bound on speculative
execution or a numeric time ceiling. See `theory/READ_COST_DECOMPOSITION.md`.

The native-target matrix also completed, with five balanced rounds at
8,388,608 keys. Median wall ns/op:

| Scenario | Original certificate | Two-owner predicate | Same-layout side | Ordinary explicit | Boxed hashbrown |
| --- | ---: | ---: | ---: | ---: | ---: |
| Hit | 262.643 | 257.845 | 267.095 | 266.983 | 254.775 |
| Miss | 170.012 | 178.406 | 157.821 | 156.701 | 83.391 |
| Dependent hit | 225.388 | 234.279 | 228.772 | 231.099 | 317.580 |

The smaller predicate again fails to establish a consistent complete-map
advantage. Its hit range is 250.27–324.40 ns, versus 255.21–274.34 ns for the
original getter. Native small n=262,144 miss improves from 57.943 to 49.289 ns,
but the large miss median reverses that direction. Preserve both results.
The original getter remains the default; the two-owner variant remains an
equivalent experimental control, not a proven replacement optimization.

Native large wall time was 255.371 s, with 248.084 s user CPU, 6.920 s system
CPU and one major fault for the whole subprocess. Those totals do not
identify a per-row cause. All four completed C8 runs, 600 raw rows, are bound
by `results/c8-runs.json`. C8 formally times only reads: zero address_changes
with zero address_checks is not an empirical address-stability check; the
unchanged ownership controller is covered by library differential tests.

Compare structures within each target. Default and native runs occupy
different time windows; their absolute wall-time difference is not a
controlled compiler causal effect. Full-set traces also do not imply that
each query's necessary working set exceeds LLC. A negative query may need
only a smaller control region, a central constraint for the next design.

## Representation decisions prompted by the failures

1. Preserve the exact full-width word in each descriptor and encode the one
   necessary region continuation certificate by legal local arrangement.
   Query identity then needs no omitted-bit decoder. Pair-order encoding is
   established prior art; the proposed contribution is this exact dynamically
   closed cell family and its fully charged hardware comparison.
2. Prove all occupancy transitions and flag changes, including an empty cell
   whose continuation flag is true. Permit more same-line field writes if
   they remove a more expensive lookup path. Keep native Box addresses fixed.
3. Measure allocation lifecycle in separate processes with variable-size full
   keys and exact destruction/address checks. Endpoint RSS/PSS does not show
   peak rehash memory or an exact fragmentation quantity.
4. Keep the explicit and boxed hashbrown controls, source freezing and complete
   negative results through this next iteration.
