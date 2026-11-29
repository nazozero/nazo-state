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

## Next frozen experiment

1. Finish the full-set large-scale maps beyond visible LLC-sized working sets.
2. Compile only live residue comparisons: sum over occupancies is 860 decoder
   entries rather than 11,664. Measure the branch/space tradeoff.
3. For exact-word queries, decode only the matched slot's home using a small
   bit plane when live residues are distinct; preserve exact fallback for
   repeated residues and all occupancies. Table addresses can then be independent
   of the comparison result. This proposed overlap must be checked in codegen
   and timing, not asserted from source alone.
4. Keep the ordinary explicit-word and boxed hashbrown controls throughout.
