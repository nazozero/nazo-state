# A stateful hardware cost contract

Issue #34, fourth research round. This is the optimization model used to reject
and redesign candidates; it is not a fitted cycle predictor. Exact key/value
semantics and the lifetime of each native owner are constraints, not quantities
that a faster benchmark may trade away.

## 1. The state includes the machine

Write a complete sequential state as `(X, rho, H)`: logical contents `X`, a
legal physical representation `rho` in `F(X)`, and hardware state `H`. The last
component includes resident cache/TLB lines, branch history, allocator state,
NUMA placement and outstanding coherence ownership. A request and its legal
transition generate an execution event graph `G`, not merely a list of moved
records. Edges include true address/data dependencies, required publication
order, branch control and serialization through an allocator or lock.

The primitive region in this experiment is an **aligned 64-byte line**, as
reported for this host. A contiguous 64-byte object without alignment may
straddle two lines. A one-word owning handle plus one 64-bit residue per
entry allows four 16-byte descriptors to fit this region; an arbitrary Rust
`T` does not. Larger designs may use a
sector, page, NUMA region or target-specific vector group, but must charge the
actual lines and instructions that implement it. The abstraction cannot make
cross-region traffic disappear.

The physical objective is the distribution of elapsed operation time under a
specified workload and machine state distribution, with capacity and lifetime
constraints. It can be written as a constrained policy problem:

\[
\min_{\pi:\,\rho'\in F(X')}\bigl(\mathbb E[T_\pi],
 Q_{.99}(T_\pi),M_{\mathrm{retained}},A_{\mathrm{rate}}\bigr),
\quad \text{exact identity and required native addresses preserved}.
\]

This is a Pareto objective unless a user supplies weights or a service-level
constraint. The current CSV batch quantiles are **not** the individual-request
quantile in this definition. Native address stability applies to the surviving
object's lifetime; deletion or replacement may end that lifetime.

## 2. What a transition must account for

| Component | Quantity to account for | What the current experiments can establish |
| --- | --- | --- |
| Cache and TLB | Read/write line sets, reuse distance, cache-set pressure, pages and dependent misses | Physical layout/byte counts and working-set sweeps; no PMU miss count on this host |
| SIMD and instructions | Vector width, comparisons, shuffles/masks, loads/stores, front-end and execution-port pressure | Static generated instructions and controlled kernel timing; no retired-instruction count |
| Branches | Outcome distribution, prediction history, recovery and dependent control | Separate hit/miss/hot/mixed paths; no measured branch-misprediction count |
| Dependency | Critical chain from query to descriptor to native key/value; ability to overlap independent requests | Full-set independent and dependent traces, plus a line-chasing calibration |
| Movement | Source/destination lines, descriptor store bytes and native payload bytes | Exact source-level accounting; this is not measured writeback or bus traffic |
| Allocation | Allocation/free count, requested sizes, capacity, metadata and retained pages | Modeled live/requested bytes plus separate-process RSS/PSS lifecycle snapshots |
| Address stability | Which pointees survive growth, compaction, deletion of other keys and replacement | Exact addresses, value identities and destruction counts checked |
| Multicore | Conflicting line ownership, false sharing, lock/fence cost, publication and reclamation | Equal outer-lock controls and immutable snapshots; no native concurrent publication theorem |

For a declared scheduling model whose event durations are valid lower bounds
and whose resource service rates are valid upper bounds, the critical path
and resource throughput provide lower bounds of the form

\[
T\ge\max\{\operatorname{CP}(G,H),
 U/r_{\mathrm{dispatch}},\ L/r_{\mathrm{load}},\ S/r_{\mathrm{store}},
 B_j/bw_j,\ T_{\mathrm{serialized}}\}.
\]

`B_j` is traffic at level `j`, not simply the bytes named in source code.
This formula is a lower bound inside that declared scheduling model, not an
equality or a measured value here. Typical or median calibration latencies
and observed bandwidth alone do not certify those bounds for the real CPU;
event latency can change as hardware state evolves during the execution.
Summing every nominal load latency
would double-count work that an out-of-order core overlaps. Conversely,
counting distinct lines alone would ignore repeated invalidations and long
dependent chains. The same set of lines can have very different costs.

## 3. Metric theorems are conditional surrogate results

For a fixed-endpoint move plan, the note `METRIC_MOVES.md` studies equal-width
handles with class-homogeneous eligibility and a region metric `d`. A useful
restricted cost family is

\[
C_{\alpha,\beta,\Phi}(P)=
\alpha\sum_{(s,t)\in P} d(s,t)
+\beta B_{\mathrm{handle}}(P)
+\Phi(R(P),W(P)),\qquad\alpha,\beta\ge0,
\]

where `Phi` is monotone under subset inclusion of source/destination line
sets. The proved shortcuts dominate all three components under the stated
fixed-class, equal-weight and region-layout assumptions. The finite oracle
checks the componentwise domination directly; it does not just choose five
convenient scalar weights.

Here `R(P)` and `W(P)` belong to the **endpoint relocation plan**: they name
the source and destination fields of retained transfers. `B_handle(P)` counts
the corresponding fixed-width endpoint transfers. They are not automatically
the complete execution graph's read/write events or bus bytes. Finder probes,
in-block compaction, temporary staging, publication/validation, allocator
accesses, and repeated ownership transfers must be included separately when
present. The physical-line subset result requires the fixed class-slot lift
or an actually one-line region specified in `METRIC_MOVES.md`. A cheaper
endpoint may still need a slower execution policy to find and realize it.

This surrogate separates **how far a handle is moved** from **which lines are
activated**. It justifies a bounded witness in its model, not a bounded-time
finder. It also does not identify physical address difference with latency.
A nearby cold line can cost more than a distant resident line; contention may
make the cost asymmetric and history dependent. A shortest-path metric fitted
to topology does not turn these actual costs into a metric. Cache state may
change after the first move, so adding fixed pair costs can itself be wrong.

The unequal-inline-weight counterexample is therefore substantive: even a
genuine line metric can require an unbounded optimal chain. Replacing native
objects with equal-size owning descriptors brings one part of a real program
closer to the theorem's premises, but it adds allocations and dependent
pointee reads. It does not prove the whole map is in the fixed-class model.

## 4. Hardware consequences for representation search

1. **Spend permutation information on a necessary decision.** If a complete
   key is stored elsewhere and a hash bit is never used for routing, recovering
   that bit is unnecessary. The ResidueMap control shows that reclaiming this
   unused bit alone does not establish an advantage for the generic candidate.
   Exact-word identities or an
   essential continuation certificate are meaningful alternative targets.
2. **Optimize read and write regions jointly.** Two or three descriptor moves
   within the already-owned line may be cheaper than one cross-line update.
   Movement count remains evidence, but is not the final objective. A simpler
   legal family with more in-line moves deserves measurement.
3. **Compile a bounded controller only after charging its footprint.** The
   first direct decoder avoids a 79-row search but occupies 23,328 shared
   bytes. The live-pair decoder shrinks that to 1,720 bytes at the cost of
   occupancy-dependent branches. The query bit planes add 512 bytes and a
   distinctness guard. Smaller tables do not guarantee faster instructions.
4. **Make zero-copy precise.** These prototypes move Box handles and never
   relocate a surviving native value. They still read/hash a borrowed key,
   allocate new owners, stage hashes during growth and move directory bytes.
   “No Clone” and stable pointees do not imply no allocation or no traffic.
5. **A local theorem needs a global locator.** The current exact route counters
   and group probing are a controlled fixture. Arbitrary queries can traverse
   a full cyclic table and mutations can update many route counters. A cell's
   bounded plan does not remove this worst case.
6. **Concurrency adds a representation constraint.** A reader must not observe
   a half-permuted code or a new stop certificate with old contents. The safe
   sequential borrow API and an outer RwLock meet that obligation differently
   from a new atomic publication scheme. Stable addresses alone do not make
   lock-free reads or reclamation valid.

## 5. Accept/reject rule for this research

A result is accepted only at its demonstrated level: a conditional theorem,
an exhaustively checked finite controller, a local kernel improvement, or a
complete workload improvement. All source checkpoints, negative results and
full raw rounds are retained. An isolated fast dependent-read case cannot
establish a general map advantage, and a noisy first failure cannot prove the
underlying mathematical family incapable of improvement.

The next representation is chosen by a concrete failed cost assumption, not
by adding layers to preserve an earlier candidate. In particular, the proposed
region-certificate family reassigns implicit information from per-record home
bits to the one routing decision that the query actually needs.

## Primary hardware and algorithm sources

- [Intel architecture and optimization manuals](https://www.intel.com/content/www/us/en/developer/articles/technical/intel-sdm.html)
- [Abseil Swiss-table design](https://abseil.io/about/design/swisstables)
- [Meta F14 design and overflow accounting](https://engineering.fb.com/2019/04/25/developer-tools/f14/)
- Host facts and PMU denial: `results/environment.json`; calibration and all
  claims about this run are tied to the source/binary manifests in `results/`.
