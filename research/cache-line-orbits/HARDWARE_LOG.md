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

## Next representation, chosen from these failures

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
