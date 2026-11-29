# From an exact permutation family to a cache-line controller

Issue #34. Fixed inherited family: [Issue #26, C4](https://github.com/nazozero/nazo-state/blob/9ab062fb5cf074a67ec35a49772ce7c636f48e9d/research/exact-orbits/orbits/RANK_TWO_THEOREM.md).
Its exact four-slot family and its two-survivor vacancy-transfer theorem are
inherited results. This note derives a physical representation, compiles its
decoder/controller, and identifies when its implicit information has a real
role. It does not claim a new global routing algorithm or worldwide priority.

## 1. The relevant hardware unit changes the optimization question

Count a vector before attempting to fit a scalar cycle model:

\[
C=(L_r,L_w,D,B,I,A,F,S,Q).
\]

Here `L_r/L_w` are distinct read/written cache lines, `D` is the dependency
depth of memory reads, `B` is descriptor/native-payload bytes transferred,
`I` is instructions/branches, `A/F` is allocation/fragmentation, `S` describes
address stability, and `Q` is coherence ownership/conflict. Static decoder
footprint, full-key hashing/comparison, and any destination search are charged.
These components overlap on an out-of-order CPU; summing nominal latencies is
not a prediction without a measured overlap model.

For four 16-byte descriptors inside one aligned 64-byte region, moving two
descriptors and moving four descriptors can dirty the same single cache line.
They still have different instruction/store-byte costs. Conversely, one
descriptor moved between distant regions can require two ownership transfers.
The inherited bound of two survivors is therefore retained as a property, not
treated as the complete objective. This is a reason to explore new families
with simpler decoders even if they allow more movement within the same line.

The current prototype has exactly one written descriptor line per successful
local insert/delete **when** its `Option<T>` occupies one word. This statement
counts distinct addresses written in the cell, not measured cache misses,
coherence messages, DRAM bytes, or writes by the global routing/allocator.

## 2. A 64-byte exact representation with stable native owners

On the measured 64-bit target the representation is:

```
residues: [u64; 4]       32 bytes
slots: [Option<Box<V>>; 4] 32 bytes
alignment and stride:   64 bytes
```

The owner can instead be `Box<Record<K,V>>`, retaining an arbitrary complete
key, deadline and non-Clone value. `Option<Box<_>>` uses its null niche; an
empty slot has `None` and residue zero. That canonical zero is not a reserved
live residue: live residue zero remains legal and is distinguished by the
slot's occupancy. `Option<u64>` does not have this layout, and the tests
explicitly reject the claim that its cell is 64 bytes.

Moving a descriptor moves ownership of a Box, not the native pointee. Safe
Rust enforces exclusive mutation; borrowed reads prevent concurrent movement
through this API. The cell by itself is not a publication protocol. A larger
Vec may relocate its cells on growth while Box pointees remain at the same
address. One allocation per native owner, allocator overhead and fragmentation
remain real costs. Pointer-sized representation is not free zero-copy storage.

When `T` is a one-word niche type, the source-level field-width model is

\[
B_{\mathrm{stores}}=16+32d,\qquad 0\le d\le2.
\]

The requested placement/removal contributes 16 bytes; each descriptor move
writes its 16-byte destination and clears its source. Compiler-elided or
combined stores, actual dirty bytes, and writeback traffic are not inferred
from that formula. Native pointee bytes moved by these local transitions are
zero. Shared tables below are read-only and do not cause shared writes.

## 3. Direct decoding without rank construction or row search

Let `m` be the four-bit occupancy mask. For slot pair `i<j`, let

\[
t_{ij}=[q_i<q_j]+2[q_i>q_j].
\]

Pairs are ordered `(01,02,03,12,13,23)`. The signature is

\[
\sigma=729m+t_{01}+3t_{02}+9t_{03}+27t_{12}+81t_{13}+243t_{23}.
\]

The six ternary comparisons encode the complete weak order of the four
stored residues. Together with `m`, this determines the visible normalized
array used by the inherited decoder. Thus every legal physical state has
exactly one decoder output. The implementation's immutable `u16` entry stores
the family-row number in its low byte and the physical-slot home bits above it.

**Zero-boundary lemma.** Because every empty residue is zero, an arbitrary
legal u64 residue tuple has the same raw comparison signature as exactly one
of these two normalized forms: live rank `r` stored as `r`, if the minimum
live residue is zero; or as `r+1`, if all live residues are positive. Empty
residues remain zero in both cases. There is no third case. Therefore
compiling these two forms for each inherited row covers all u64 labels,
including duplicates, zero and `u64::MAX`. The 158 candidate forms produce
110 different signatures, with no conflicting output.

The decoder occupies **23,328 shared bytes** (`16*729*u16`). The code touches
only valid signatures during normal operations, but its full address span and
cache-set footprint must still be reported. An invalid signature panics rather
than silently inventing a key. This is a new compilation of the fixed decoder,
not a proof that this signature or table size is optimal.

`decoded_homes_legacy` retains the inherited rank computation followed by the
79-row search on exactly the same 64-byte cell. It separates decoding changes
from data-layout changes in local measurements. `find_legacy_eager` and
`find_legacy_lazy` additionally separate decoder compilation from early miss
filtering; a miss does not automatically establish a faster decoder.

## 4. Constant-time plan discovery in the finite family

After decoding the old row, an insertion's relative position is determined by

\[
\ell=\#\{i:\text{occupied }i,\ q_i<q\},\qquad
e=\mathbf1[\exists\text{ occupied }i:q_i=q],\qquad h\in\{0,1\}.
\]

The action index is `4*ell+2*e+h`. Counting repeated smaller residues is
intentional. Once the old row is known, the occupied-count prefix `ell` and
equality bit `e` uniquely select a gap or one existing residue class. Prefix
counts strictly increase between different residue classes. Two-home equality
with an already-present exact key is rejected before planning.

The old block contains at most three records for an insertion, so these
actions fit indices `0..15`. Deletion uses `16+physical_slot`. All 79 rows
therefore need only `79*20*u16 = 3,160 bytes` of immutable plans. A plan holds
validity, zero/one/two ordered source-destination moves, and the inserted slot.

The generator enumerates every legal exact endpoint in the inherited family,
rejects more than two changed survivors and any two-cycle, and chooses a
minimum-survivor endpoint with the inherited lexicographic tie break. It then
orders moves only when the destination is vacant. The runtime follows that
plan directly; it does not scan the family or solve a matching problem.

**Correctness theorem.** The signature is constant under the relevant
order-preserving relabeling, and the action index identifies the same request
in the common old/new residue order. The compiled endpoint therefore performs
the exact request. Every ordered move goes into a vacancy, preserving each
opaque owner and its identity, and the endpoint belongs to the same closed
family. Induction from the empty cell gives all sequential histories. This
theorem inherits the accepted family; it is not extrapolation from timing.

The independent checker imports neither generator functions nor a solver. It
reconstructs all **273** concrete four-residue physical states and **1,704**
changing requests, enumerates exact endpoints, and checks minimum executable
recourse. Its histogram is `0:260, 1:782, 2:662`, matching the parent. Extreme
label checks test the zero-boundary lemma. Damaged home and missing-plan controls
are rejected. Separate safe Rust checks exercise extreme labels, borrowed
reads, native-owner addresses and destruction counts.

The compiler turns finite-family search cost into **26,488 bytes** of shared
decode/plan storage. It does not show that the family is optimal under a CPU
instruction model or that another family cannot have a much smaller decoder.

## 5. Lazy lookup and its exact semantic boundary

For a query residue, compare it with the four stored residues and intersect
with occupancy. A zero match mask proves absence without decoding home bits.
If the cell stores exact `(q,h)` identities directly, a nonzero mask must still
be filtered by decoded home. The two keys `(q,0)` and `(q,1)` are different.

If the residues are merely 63-bit hashes of arbitrary full keys held by native
owners, the caller can inspect candidate full keys instead. Full-key equality
then decides identity, including hash collisions. This often removes decoding
from the query path, but it also changes the role of the hidden bit. Section 7
shows why it would be wrong to credit that change as a unique orbit advantage.

## 6. Product closure with a cache-line-local routing bit

For a packed cell require live `q<2^63`. Interpret only the low 63 bits of
each residue word; use bit 63 of word zero as an independent Boolean `b`.
The physical code is now the product of the inherited family and `{0,1}`.

**Product theorem.** For either value of `b`, masking high bits reconstructs
the same exact local map. The zero-boundary decoder and every inherited local
transition therefore remain valid. Store operations preserve the metadata at
physical word zero and move only the lower residue bits. Thus a legal
descriptor transition keeps `b` unchanged, while toggling `b` leaves all exact
keys and owners unchanged. This remains true if word zero is empty or if a
descriptor moves into or out of slot zero.

`OrbitCell<T,true>` implements this rule through `residue` and `set_residue`;
`set_continuation` changes only the reserved bit. An assertion rejects a packed
insertion with a 64th residue bit. Full-width `OrbitCell<T,false>` retains the
entire u64 universe and has no reserved bit. The theorem is about completed
sequential states. Publication of a new local map and a new global routing
certificate must be synchronized by the caller.

If `b` means that a probe path may continue beyond this cell, reading that
certificate uses a line already required for the local comparison. Side
crossing counters still consume space and updates; writing one Boolean is not
a substitute for maintaining exact multiplicities. Routing and overflow
certificates are established techniques. The new-to-project construction is
their explicitly charged product with this exact physical representation.

## 7. A mandatory falsification control: dropping an unused hash bit

Consider the experimental arbitrary-key map where the word represents a hash
`H`, with `q=H>>1` and `h=H&1`. Full keys remain in the native owners. Lookup
first compares `q`, then checks the complete keys; it does not use decoded
`h`. For practical capacities the selected bucket route also depends only on
bits retained in `q`.

**Redundancy proposition.** Under these premises, an explicit representation
can store the same 63-bit `q`, retain its owners, and use the same high bit for
the continuation certificate. It can decide key identity by the same complete
key equality. No home decoder or permutation repair is required for exact map
semantics. A collision of the omitted bit is not a semantic collision because
the full keys are still present. At a minimum, such a map is a required fair
control. Comparing only against an explicit 64-bit fingerprint would not
establish that the implicit home information caused the read advantage.

This is not merely a vanishing-probability argument. Correctness holds for
adversarial equal fingerprints if the control retains exact full-key collision
handling. Keeping separate full-hash fibres, merging equal-q fibres, and their
native-list costs must be documented, rather than ignoring collisions. Growth
may need to hash a native key again if a new route uses the discarded bit;
that work must be charged. It does not justify requiring an unused fingerprint
bit during the current semantic workload.

The counterexample is a real rejection of the proposed *causal explanation*,
not a rejection of the exact family or its compiled controller. The proper
response is to identify where the missing information is actually needed.

### A legitimate subsequent role: exact u64 keys

For an exact-u64-key dictionary, take `q=key>>1`, `h=key&1`, and keep only the
native value in `Box<V>`. The full key is reconstructed from the cell; it is
not duplicated in an external owner. Now removing `h` really does conflate
`key` with `key^1`. An explicit-63 control must store/recover the missing
identity information somewhere and pay its space, loads or layout costs.
This is an ordinary exact-key requirement, not an artificial demand to keep
all bits of an auxiliary hash.

The same 64-byte region can consequently hold four complete u64 keys, four
stable owner pointers and an independent continuation flag. An ordinary
64-bit-key/64-bit-pointer layout uses all 512 physical bits for its descriptors
and has to obtain the flag elsewhere or alter its representation. Permutation
degrees of freedom supply the missing state here; this deduction does not
prove superior speed against every alternative representation or tagged
pointer layout. An exact-u64 experiment is a useful next candidate; its result
must remain separate from arbitrary variable-length keys.

## 8. Why global lookup/movement is still an open research problem

The dense ordered product in #26 has a forced `Omega(B)` crossing example.
Changing its local decoder cannot remove those required block-membership
changes. A hash-directed experimental router instead changes that invariant
and pays routing state, concentration handling and resize work. Those are
explicit experimental scaffolding, not a newly proved global searchable orbit.

A line-level mathematical next target is to allow more descriptor permutations
within the same dirty line while minimizing comparison depth and decoder
footprint, then preserve the missing identity information in a genuinely used
global state variable. The exact-u64 role above is one such testable setting.
For arbitrary keys, finding a necessary shared information role remains open.

## 9. Reproduction

```
python3 research/cache-line-orbits/verification/orbit_generate.py
python3 research/cache-line-orbits/verification/orbit_verify.py
rustc +1.100.0 --edition=2024 -D unsafe-code -O --test \
  research/cache-line-orbits/prototype/src/orbit_cell.rs -o /tmp/orbit-cell-tests
/tmp/orbit-cell-tests
cargo +1.100.0 run --release \
  --manifest-path research/cache-line-orbits/prototype/Cargo.toml \
  --bin cell_bench -- --cells=64 --iterations=1000000 --rounds=5
```

The local benchmark reports complete run samples, not per-operation latency
percentiles. It keeps the parent scan, parent scan with early misses, and the
compiled decoder separate on one physical layout. The remove/reinsert row has
two native descriptor operations per iteration and reports that denominator.
It deliberately excludes full-key hashing, allocation and global routing;
whole-map experiments must supply those missing costs. Timing execution and
machine/run provenance are saved separately by the coordinating researcher.

## 10. Second hardware iteration: a 1,720-byte live-pair decoder

The first 23,328-byte decoder treats every occupancy as if all six residue
comparisons carried information. That is a construction cost, not an
information-theoretic requirement. Fix the occupancy mask `m`, let `k` be its
population, and retain only comparisons between two occupied slots. There are
`binomial(k,2)` such comparisons. Allocate a consecutive ternary stratum for
each mask. Its total is

\[
\sum_{m=0}^{15}3^{\binom{\operatorname{popcount}(m)}2}
=1+4+6\cdot3+4\cdot27+729=860.
\]

The same two-byte state/home entry therefore needs **1,720 bytes**. The stratum
offsets in numeric mask order are
`[0,1,2,3,6,7,10,13,40,41,44,47,74,77,104,131]`.

**Live-pair theorem.** Occupancy and the weak order of the occupied residues
determine the exact normalized visible state. Discarding all empty-related
comparisons loses no decoder information. Each admitted state therefore has
the same state ID and home bits in the compact table. The result holds even
if the inactive residue words contain arbitrary stale u64 values.

The implementation uses constant offsets in occupancy-dispatched expressions,
avoiding a dependent offset-table lookup. A full block still computes six
ternary comparisons; a three-record block computes three, a two-record block
one, and a singleton none. The full/partial branch and the partial-mask
dispatch are real instruction/prediction costs. A smaller table does not alone
prove lower latency.

`insert_compact`, `remove_compact`, `entries_compact` and
`into_entries_compact` use that same compact state ID. Their controller still
reads the original **3,160-byte plan table**, because the state/request mapping
and selected physical moves have not changed. Their active shared decoder and
controller storage is **4,880 bytes**. They do not secretly call the original
23,328-byte decoder during planning or iteration. Original and compact paths
share a const-selected mutation core to avoid a second mutation protocol.

The shared executor continues clearing inactive residue words, so callers can
interleave original and compact APIs. The compact theorem permits a future
representation whose inactive words need not be cleared. That further write
optimization is not claimed or timed in the present implementation: doing it
only in one public mutation method would break interoperability with the old
decoder's canonical-empty signature.

## 11. Query-local bit planes and the exact equality guard

When all live residues are distinct, their normalized order is completely
specified by the six Boolean comparisons `b_ij=[q_i<q_j]` restricted to live
pairs. For a fixed occupancy `m` and a known matching slot `s`, its home is one
Boolean function of these comparisons. Put its truth table in a single u64.
All `(m,s)` pairs occupy `16*4*8 =` **512 bytes**.

For partial occupancy, the compiler completes **every** assignment to
empty-related comparison bits with the same required home. This removes any
dependence on inactive residue bytes without a runtime masking table. There
are 920 fixed truth-table assignments across admitted distinct-residue states;
unreachable inputs remain outside the correctness claim.

The query first computes its exact residue-match mask. A zero mask returns a
miss. A singleton mask identifies `s` and proves that no other live residue
equals the query residue. Checking that the remaining live residues are
pairwise distinct takes at most three additional equality comparisons. Under
that condition, the selected home is

\[
h_s=(\mathrm{plane}[4m+s]\gg
 (b_{01}+2b_{02}+4b_{03}+8b_{12}+16b_{13}+32b_{23}))\ \&\ 1.
\]

The plane address depends on occupancy and query slot, not on the six order
comparisons. Its load can therefore overlap those comparisons instead of
following them as an indexed load. This is a dependency-graph opportunity,
not a measured CPU guarantee. The distinctness guard and its branch/dispatch
must also be paid. Repeated residues fall back to the compact general decoder;
two equal residues can carry different home bits and different native values.
The complete query-local path uses **2,232 bytes** of read tables and, with
compact mutations, **5,392 bytes** of active read/controller tables.

### Why the equality guard cannot be removed

Two inherited admitted normalized exact states are

```
A = [0,5,3,-1]     visible residues = [0,2,1,empty]
B = [1,3,2,-1]     visible residues = [0,1,1,empty]
```

Exact proof labels are `2*rank+home`. Both states have occupancy mask 7,
six-less-than signature 3, and query-residue-zero match mask 1. Yet the live
record in slot zero has home zero in A and home one in B. Thus neither six
less-than comparisons nor those comparisons plus the query's own equality
mask determine the required home. Equality among the **other** records
matters. This is a concrete counterexample, not an appeal to the old decoder's
cubic degree or a general lower bound on all possible features.

### Executed validation for both candidates

The independent checker reconstructs all 273 inherited concrete states,
three extreme native label alphabets and three arbitrary inactive-word
patterns: **2,457 physical tuples** and **24,570 exact hit/miss queries per
candidate**. It checks both homes, repeated-residue fallback, zero and maximum
u64 values, all occupancies, all compact Rust table literals and all 64 query
plane words. Corrupted compact and plane controls are rejected.

Safe Rust 1.100.0 additionally checks every family row with extreme keys,
**3,160 compact insert/delete requests**, borrowed/consuming iteration and
pointee addresses. Its 20,000-request non-Clone sequence mixes original and
compact mutations, checking exact ownership and one destruction per native
object. The local benchmark now includes `compact_lut`, `compact_lazy` and
`query_local` alongside the frozen algorithm choices.

These proofs justify running the candidates. They do not decide the performance
ranking. In particular, a singleton has no meaningful pair comparison while
the first query-plane implementation still computes all six Boolean features.
If that cost is visible, a full-distinct-only plane fast path with compact
fallback for partial occupancy is a further precisely scoped refinement.
