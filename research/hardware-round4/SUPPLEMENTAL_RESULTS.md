# C3 supplementary feedback: #24, #27 and #29

## Evidence boundary and integrity

The screen completed **92 retained rows: 69 throughput rows (23 configurations,
three repetitions each) and 23 separate allocation-census rows**. There was no
per-operation timing sample, no warmup pass, no concurrent benchmark launched
by this runner, and no discarded outlier. Each operation retained its stated
algebraic semantics; the controls and favorable workload restrictions are in
[`supplemental/README.md`](supplemental/README.md).

- Source checkpoint: `17c4ca28c8e4dea141d6d5a52ea5f82f6537c64f`.
- Supplemental binary SHA-256:
  `c747b2d810241c241b722db5da51d3e39809622804d4fb7f125cf6a731a6d44f`.
- Raw JSONL SHA-256:
  `8ad1bd22db917a21cf62a9a7767f117412193f6d9ef9030fc31d0415a230d00b`.
- Exact compiler: Rust 1.100.0, Edition 2024; opt-level 3, codegen-units 1,
  LTO explicitly off, panic abort. This is an independent binary, not the C2
  or main C3 harness binary.
- Logical affinity was applied to CPU 0 and verified as `[0]` before and after
  the screen; subprocesses inherited it. **Physical resource exclusivity was
  not established.**
- Frozen source and binary hashes were verified both before and after the
  matrix. All per-run expected digests and all cross-representation digests
  matched. Focused pre-measurement checks compared each operation to an
  independent oracle: #24 8,192 comparisons, #27 6,144, #29 12,489.
- Hardware counters, actual moved bytes, and all latency quantiles are null.
  Allocation-census rows have null timing. All evidence remains
  **`exploratory_shared_host`; the formal hardware performance gate is blocked.**

Some ranges are very wide: for example, the #29 pair clock at 65,536 events
spans 23.982–88.482 ns/op, and the #24 dense-defect construction at `q=256`
spans 5,351.170–28,028.355 ns/op. These observations reinforce the blocked
formal gate. Three repetitions do not establish a stable timing distribution
or a causal hardware-counter explanation.

The tables give **median [minimum, maximum] nanoseconds per stated composite
operation**, using all three runs. No entry is a CPU-cycle estimate or a
complete-engine throughput comparison.

## #24: a real sparse work reduction and a dense representation penalty

One operation performs an equal XOR change to both positions of one low/high
pair, then evaluates one exact cyclic coefficient in 64 GF(2) lanes. Both
representations receive the same trace and retain the full exact logical
factors. This favorable update family preserves the current defect support;
arbitrary support-changing updates are not measured here.

| Half-length `q` | Current defects per factor | Original sparse construction | Full-array direct control |
|---:|---:|---:|---:|
| 256 | 2 | 29.911 [29.261, 31.289] | 366.843 [321.666, 2,364.022] |
| 256 | 256 | 7,263.887 [5,351.170, 28,028.355] | 330.824 [330.725, 2,316.980] |
| 4096 | 2 | 32.617 [30.399, 32.992] | 12,000.521 [11,837.236, 12,375.801] |
| 4096 | 4096 | 231,933.148 [226,242.100, 241,415.425] | 12,377.388 [12,208.000, 12,454.358] |

All eight operation traces performed **zero allocator calls during the census**;
construction and destruction were excluded. The large dense penalty therefore
cannot be attributed to hot-path allocation calls in this workload. It also
cannot be assigned to cache misses or branches without counters. The direct
control is a simple exact reference, not the best mature convolution method.

The original source exposes the mathematical work distinction: for supports
`s_x,s_y`, the sparse formula visits `s_x+s_y+min(s_x,s_y)` support entries and
performs at most `min(s_x,s_y)` sparse lookups, in addition to its high-half
reads. Its current BTreeMap representation makes those lookups and traversals
physical work. When both supports are dense, the direct exact program is a
constructive witness that logarithmic sparse-lookup overhead is **not a
semantic necessity** for this operation.

**Next mathematical problem:** derive an exact representation transition rule
whose cost includes converting the live defect representation, retaining
arbitrary point-update correctness, and paying for future support changes.
The present experiment gives two endpoint regimes; it does not identify a
hardware-independent density threshold. A follow-up must separate (a) the
bilinear identity's reduction in required live data, (b) sparse lookup costs,
and (c) the cost of maintaining a representation as the support changes. A
threshold chosen from these two timings alone would not solve that problem.

## #27: the certificate is small, but selecting and materializing it is not free

One operation updates one raw symbol and its two encoded hints, then recovers
a target while that target and two more raw symbols are unavailable to the
decoder. All hints are available. The control subtracts available raw
contributions from every hint and solves the three unknowns in GF(256). It is a
**simple all-hint decoder, not an optimal or best mature decoder**.

| Hints `H` / raw symbols `H(H−1)` | Original fresh-plan construction | All-hint control |
|---:|---:|---:|
| 3 / 6 | 1,853.579 [1,843.359, 1,885.906] | 416.965 [395.087, 1,368.674] |
| 8 / 56 | 1,821.095 [1,802.788, 1,862.591] | 1,997.114 [1,560.007, 2,115.100] |
| 16 / 240 | 1,976.134 [1,834.714, 2,318.986] | 7,289.166 [6,596.476, 7,511.196] |

Each trace contained 4,096 composite operations. The separate census records:

| Hints `H` | Candidate allocator calls | Candidate reallocations included in those calls | Candidate requested bytes | Control calls / requested bytes |
|---:|---:|---:|---:|---:|
| 3 | 23,597 (5.7610/op) | 7,213 | 1,051,456 | 4,096 / 49,152 |
| 8 | 28,765 (7.0227/op) | 12,381 | 2,838,528 | 4,096 / 131,072 |
| 16 | 30,674 (7.4888/op) | 14,290 | 4,546,112 | 4,096 / 262,144 |

The candidate made 16,384 non-reallocation allocation calls and 16,384 frees
in every trace, four of each per operation. These are actual allocator API
counts from a separate census, not source estimates. Requested bytes count
capacity requests including reallocations, not moved bytes or live memory.
Both representations retain identical raw/hint vector capacities: 9, 64 and
256 bytes at these scales. Temporary plan storage is additional.

The original selector already generates edges incident to at most three
potential vertices. It **does not scan all `H(H−1)` raw positions** when making
a plan. The remaining costs include temporary vectors and growth, finite-field
normalization, coefficient construction, sorting the raw witness, and reading
that witness. These timings do not isolate their individual contributions.
The small `H=3` result demonstrates that a reduced recovery support alone is
insufficient to predict elapsed time.

### Derived follow-up proposition: stream the exact ordered witness

This is a mathematical follow-up, **not an implemented or measured C3
optimization**. Let the final selected normalized potential be `q`, with its
nonzero support `Q` stored in increasing vertex order and of size `r <= 3`.
A raw edge has ordered endpoints `u < v`, copy `t` in
`{0,1}`, gain `a_t` in `{2,8}`, and identifier

\[
\operatorname{id}(u,v,t)=v(v-1)+2u+t.
\]

Its recovery coefficient is

\[
c_{u,v,t}=q_u+a_tq_v
\]

in the same GF(256) as the predecessor. Normalization makes the target's
coefficient one and both unavailable edges' coefficients zero. Hence the
target is exactly the sum of the selected hint terms and all other nonzero raw
terms. Every nonzero raw term is incident to `Q`.

Generate `v=1,...,H−1` in increasing order. If `v` belongs to `Q`, generate
every `u<v`; otherwise generate just the vertices in `Q` smaller than `v`, in
increasing order. For each pair generate copies 0 then 1, and omit the target
and any zero coefficient **before reading the raw value**.

**Proof.** Every edge incident to `Q` has exactly one larger endpoint `v`.
When that endpoint is active the first branch emits it; otherwise its smaller
active endpoint is emitted by the second branch. No other edge is emitted and
no edge is duplicated. The `(v,u,t)` ordering agrees exactly with increasing
identifier. Filtering zero coefficients and the target therefore produces
the same raw-entry order as the predecessor's completed `sort_unstable_by_key`.
The forbidden entries have zero coefficient, so the access restriction is
preserved. Enumeration costs `O(rH)` scalar work and `O(r)` auxiliary state,
without a materialized raw vector or sort. The recovery sum and raw address
sequence are unchanged.

The selected potential can also be represented with at most three stack
entries: a component reachable through at most two forbidden edges has at most
three vertices; inconsistent parallel constraints are rejected as in the
original selector. The original two-seed order, normalization and strict
smaller-cardinality replacement rule must be preserved: an equal-size second
candidate must not replace the first merely because its recovery support is
also small. Otherwise the chosen potential and raw read trace may change.
The `O(rH)` bound covers full enumeration control work, not just successful
outputs; potential selection and field inversion remain separately charged.
The claim is about this fixed gain family and its exact ordered recovery
program; no novelty claim is made for general edge-streaming techniques.
This converts the allocator finding
into an **exact sufficient-state and ordered-enumeration question**, with an
explicit proof obligation. The next checkpoint should compare every emitted
term and chosen potential against the pinned generic selector, then measure
selection plus recovery together. It must retain the generic variant and
the existing access restriction.

## #29: two-word stamps reduce retained physical representation

One operation inserts an event in the alternating width-two family, then tests
membership in the union and intersection of two retained principal ideals.
All old events remain queryable. The original frozen-cut representations keep
their original snapshot and color-index bookkeeping; this additional work is
included and disclosed, not silently removed from the control.

| Retained events | Two-word pair clock | Dense frozen cuts | Run-index frozen cuts |
|---:|---:|---:|---:|
| 64 | 30.406 [28.172, 34.859] | 130.156 [127.094, 130.234] | 188.250 [184.375, 209.453] |
| 4096 | 29.812 [26.758, 49.791] | 79.150 [77.083, 101.522] | 213.622 [174.297, 1,167.439] |
| 65536 | 84.286 [23.982, 88.482] | 234.579 [228.300, 245.332] | 605.911 [518.540, 658.674] |

The capacity calculation uses the actual compiled Rust types and actual Vec
capacities after the history. It excludes allocator headers, stack control
fields and any process overhead; it is neither RSS nor memory traffic.

| Events | Pair / dense / run retained vector capacity bytes | Pair / dense / run allocator calls | Pair / dense / run reallocations included |
|---:|---:|---:|---:|
| 64 | 1,024 / 4,608 / 5,632 | 5 / 15 / 15 | 4 / 12 / 12 |
| 4096 | 65,536 / 294,912 / 360,448 | 11 / 33 / 33 | 10 / 30 / 30 |
| 65536 | 1,048,576 / 4,718,592 / 5,767,168 | 15 / 45 / 45 | 14 / 42 / 42 |

At 65,536 events the retained vector payload is exactly 1 MiB, 4.5 MiB and
5.5 MiB respectively. The pair clock stores 65,536 event records and no color
or snapshot records; each frozen implementation stores 65,536 of each. On
this family the run representation has one index run per event, so it does
not compress the index. The clock's actual representation reduction is more
robust evidence than a precise timing ratio on this host. Neither the timing
nor the capacity difference establishes an engine-level improvement or
generalizes to every width-two presentation.

**Next mathematical problem:** characterize richer dependency classes that
admit online immutable principal-ideal coordinates, with exact membership and
coordinatewise union/intersection of generated ideals, while bounding both
coordinate count and per-insertion discovery work. The current experiment
links the existing width-two construction to real retained state and index
dependencies. It does not prove that the same coordinate count works for
greater width or that native value lifetime and concurrent publication have
been solved.

## Retained artifacts and reproducibility

- [`results/supplemental-c3.jsonl`](results/supplemental-c3.jsonl): all 92 rows.
- [`results/supplemental-c3.csv`](results/supplemental-c3.csv): the same rows.
- [`results/supplemental-c3.provenance.json`](results/supplemental-c3.provenance.json):
  compiler/build/source/binary identity, checks and resource limits.
- [`results/supplemental-c3-summary.json`](results/supplemental-c3-summary.json):
  all 23 groups, all timing repetitions, range and census aggregates.
- [`supplemental/SOURCE_MANIFEST.json`](supplemental/SOURCE_MANIFEST.json):
  complete predecessor SHA/path/hash ledger.

Recreate the aggregate without running another measurement:

```sh
python3 research/hardware-round4/scripts/summarize_supplemental.py \
  research/hardware-round4/results/supplemental-c3.jsonl \
  research/hardware-round4/results/supplemental-c3-summary.json
```

The summary script checks retained-row hashes, required null fields, row
counts and provenance flags. It computes each repetition as
`elapsed_ns / operations`, then median/min/max over all three values. It does
not filter unusual runs or relabel missing counters as estimates.
