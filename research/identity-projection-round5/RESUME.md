# Recovery checkpoint R3: compiled physical family and stronger controls

Working branch: `research/34-identity-projection-round5`.
Parent #34 remains `1778a60935b851e463d02cc05b3a7b50d20b8fd3`.
Frozen inputs and inherited limitations are in `FROZEN_INPUTS.md`.
No branch is merged into main. The Issue remains an open research task.

## Source and evidence chain

- R0: `2e715b3b5c61f0b9cef834761826bb3f6015c6fa`, initial hypotheses.
- R1: `1f792de485078c8c6d20e5fbab398bb5e1830ddf`, joint projection,
  complete native dictionary, adaptive P-prefix proof and first harness.
- R2: `eebc84266b024631b0f0bb3d098c53e8f38a846f`, pointer quartet bridge,
  same-layout explicit-bit control, query census and lean Swiss control.
- R3 is the commit containing this checkpoint. It freezes the compiled
  pointer controller, common migration-copy correction, three-bit local
  families and source-bound experiment runners before C3 timing.

Completed campaigns retain all rounds, independent structural diagnostics,
source/binary/data hashes, balanced order and explicit operation units:

- `results/c1-native-{small,large,long}`: 1,200 timing + 150 census rows,
  all R1 source. A retained tag window avoids 291,907 native migration-hash
  reads at n=262,144 yet worsens complete growth and later negative queries.
- `results/c2-native-split`: 864 timing + 162 census/query-census rows,
  all R2 source. A large preallocated split exercises the encoded first bit.
  Pointer order and an explicit bit avoid the same main native hash loads;
  the reference pointer controller is substantially more expensive.
- `review/C1_MEASUREMENT_REVIEW.*` independently audits C1.
- `review/R2_BINARY_REVIEW.*` and selected assembly bind the actual measured
  R2 ELF. Stack copies and a 312-byte staging memcpy motivated the common
  R3 correction; R2 observations are not retroactively rebound.

All timings remain shared-guest exploratory wall time. Logical CPU affinity
is not physical exclusivity; PMU counters are unavailable. Batch quantiles
are not individual service latency. The #35 formal-hardware gate is unchanged.

## What R3 implements and proves

The complete sequential map has seven modes, stable owning native nodes,
arbitrary Hash/Eq keys, exact full-hash collision fallback, dynamic growth,
shrink, refinement, deletion/reinsertion and native lifetime accounting.
Sixteen library tests and strict all-target Clippy pass, including 168,000
public-API differential operations. The compiled quartet controller has 2,538
immutable table payload bytes, matches every selected reference transition
over 46 normalized states, and passes 4,000 native Box address/reuse comparisons.
Ordinary queries do not decode pointer order. All modes now drain old tiles
in place with `iter_mut()`; actual new binary behavior still needs inspection.

Mathematical results include projection-congruence closure, shortest legal
local moves, Hall deficiency, future-route refinement, a distinct-address
bridge to #26, all-occupancy permutation capacity and a grouped-count control.
The local 24-owner fixture implements three future bits per owner through
permutation or eight physical class blocks with packed counts. The count word
supplies candidate intervals, main-class exclusion, movement boundaries and
the next three split classes. Global integration of that grouped family is
not implemented. VQF/Prefix Filter prior art restricts any originality claim
for grouping and interval filtering; see the review.

`theory/permutation_window.rs --bench` is a local representation experiment:
class is an independent supplied attribute and changes for a reinserted serial
key. This is retagging, not a deterministic-hash dictionary trace. Both local
controls share the same trace and exact native ownership contract.

The adaptive P/Q validated-cover proof is conditional on serial Release
publication, Acquire first reads, complete later validation, nonrepeating words
and safe native lifetime. The grouped count-word/stamp relation is a hypothesis
with explicit ABA and false-miss controls, not a native concurrent protocol.

## Next executable steps

Use a detached checkout of R3. Run serially with no other builds or experiments:

1. `measurement/runner.py --name c3-native-compiled --source <R3> --suite compiled --controls compiled --target native --cpu 0`
2. `measurement/run_local.py --source <R3> --cpu 0`

The complete-map suite includes timed initial reservation and all native
insertions, independent/dependent reads, sustained churn and a preallocated
single split. Five controls receive five balanced rounds at 16,384 / 262,144
records. The local suite uses two tile footprints and six alternating rounds.
Review the new binary and all source-bound measurements independently, then
commit raw aggregate results, the Chinese report and final recovery checkpoint.
Do not merge main or claim a general performance breakthrough from this work.
