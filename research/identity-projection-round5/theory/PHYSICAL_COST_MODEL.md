# Physical cost object: observations, dependencies and ownership

This note interprets the completed fifth-round constructions and campaigns;
it introduces no new experiment, CPU lower bound or concurrent implementation.
All executable evidence uses Rust 1.100.0 / Edition 2024. R3 source is
`e3044069ffa13af9d0ee42740cb25db460f3d146`; R2 assembly is separately pinned.
The model asks which real observation or state transition a representation
removes, shares or replaces. Saving metadata bits alone does not answer it.

## 1. Begin with the physical unit, then the emitted program

[The environment probe](../environment.json) reports 64-byte cache lines.
It does not establish exclusive physical caches or cores; all four PMU
probes failed. The timing evidence is shared-guest wall time, not measured
retired loads, cache misses, memory-controller bytes or coherence events.

[The map layout](../prototype/src/lib.rs) has one aligned 64-byte header
and three aligned-by-layout owner lines: eight native owning pointers per
line, 24 total. The header contains 48 tag bytes, an overflow head and a
word used by the explicit-bit control. The **persistent tile footprint is
four lines**. A query need not demand-read all four. Nor does an allocated
native object of at most 64 bytes necessarily occupy one line: its alignment
and accessed field offsets matter, and arbitrary keys may own other buffers.

The source matcher specifies **three 128-bit comparison loads** over those
48 bytes, followed by mask extraction. This is one header-line footprint,
not three line fills. The actual R2 and R3 binaries each combine them into
one 128-bit and one 256-bit comparison memory operand; separately pinned
evidence is in the [R2 review](../review/R2_BINARY_REVIEW.md) and
[R3 review](../review/R3_BINARY_REVIEW.md), with their hashed assembly excerpts.
Source intrinsic counts therefore do not fix the executed instruction count,
let alone latency. R2 instruction addresses are not R3 evidence.

## 2. The cost object is a state-dependent trace graph

For an operation x and initial machine/cache history h, describe
`C(x,h) = (D, R, W, A, P)`. D is the executed operation/dependency graph;
R and W are accessed address/width sets, mapped to distinct cache lines;
A records allocation, destruction and retained lifetime; P records atomic
publication, validation and retry work. Persistent layout size is a separate
input. This is an accounting object, not an additive cycle formula.

| Quantity | What it establishes | What it does not establish |
|---|---|---|
| Allocated line footprint | Layout capacity and possible resident working set | Lines fetched by an operation |
| Source logical event count | A specified branch performed a hash read, move or candidate check | Executed loads, misses or bus transactions |
| Emitted binary path | Instructions, field offsets and data/control dependencies exist | Their frequency or cache residency |
| Runtime retired-load/traffic evidence | Only the events a supported instrument actually measures | Equality of retired instructions and memory transfers |
| Wall time | Elapsed time for the declared timed region and trace | A decomposition into the above causes |

Many references can hit one resident line; one reference can cross lines.
A prefetch or speculative access can add traffic absent from the successful
logical path. A retired load need not fetch from memory. Stores, writebacks
and coherence transactions are not interchangeable counts. No coefficients
for a universal `time = a*probes + b*moves` are inferred here.

The ordinary successful main-query graph contains these dependencies:
query key/hash → tile address → header/mask → selected owner address →
native hash/key check → returned value. These are program dependencies,
not a claim that every edge contributes an uncancelled cache-miss latency.
Multiple independent queries can overlap; the dependent benchmark instead
uses the returned native value to select the next key. R2 inspection confirms
that final dependency remains in the measured binary.

For candidate slot set S, the main directory read support is contained in
the header plus owner lines `{floor(s/8): s in S}`. The zero-mask path skips
main owners, but still checks the overflow head. An occupied spill chain
adds native-link dependencies and exact comparisons. The logical graph must
include those branches even when the expected chain is short.

Each selected main owner exposes a native cached hash. Full key equality
is required on matching hashes; its actual work depends on K, early mismatch
and any separately allocated key data. Reading or consuming a native value
adds the relevant native-field accesses. Fingerprints cannot discharge exact
collisions, and zero-copy ownership does not remove these address dependencies.

## 3. What the representation proofs actually remove

The [projection-closure theorem](PROJECTION_CLOSURE.md) allows the already
read header to answer both candidate and legal-move predicates. In its
restricted placement family this removes native-node reads used only to
recover eligibility. It does not make that restriction beneficial: free
placement in the same tile is the necessary control when all tag lanes are
already scanned. A saturated Hall cut certifies blocked placement, not
global key absence; spill checking is still required.

The [future-window construction](FUTURE_REFINEMENT.md) changes the growth
graph from `owner → native hash → destination` to a route derived from the
old tile and retained header bits. The owner still has to be transferred.
R2 disassembly confirms a projected branch bypasses the main native hash
load; allocation, initialization, destination writes and overflow remain.
R3 confirms that bypass, including the explicit-bit control, and removes
the specific old 312-byte reserve staging copy in all seven inspected u64
mode symbols. The common iterator correction is not a pointer-family gain;
the new source's matched controls must be used. Static absence of that copy
does not quantify saved runtime bytes or cycles.
For a full 15-bit window within the hash word, consuming `0<=d<=15` bits
leaves `15-d` conditional filter bits. Under the stated independent-uniform
model, false candidates scale as `n/2^(15-d)`;
that expected count is not a cache-miss or latency theorem.

The [pointer family](POINTER_ROUTE_FAMILIES.md) supplies one future route
bit from exact live address order, keeping 15 explicit bits after the first
split. It replaces the hash edge with owner-rank/decode work. The query path
does not decode that order. The compiled controller replaces family search
with rank-indexed tables, but adds **2,538 bytes of immutable table payload**
and dependent accesses; see [controller note](../publication/COMPILED_CONTROLLER.md)
and [R3 contract review](../review/R3_CONTROLLER_REVIEW.md).

The same-layout explicit 24-bit control gets that bit from a header word.
Both it and the pointer family avoid the same migration hash dependency;
only the latter must maintain the implicit permutation. Neither wins a
tile line here. Sharing a line is weaker than sharing an already computed
word: extra extraction, stores or dependencies can remain within one line.

The [grouped-count control](GROUPED_ROUTE_CONTROL.md) is established quotient
grouping, not a newly invented index. Its count word supplies query intervals,
main class-negative exclusion, move boundaries and future routing. A packed
prefix multiplication reuses that observed word, while introducing its own
arithmetic dependency. Forty counters bits are not space-optimal: the cited
unary header fits 32 bits. Neither variant eliminates spill or exact equality.

## 4. Bounded moves need a write-support and lifetime account

A direct owner move writes destination and source owner words and updates
their tags. For a quartet, both owner words lie in **one** owner cache line;
its persistent write support is that line plus the header. Two moves need
not acquire more distinct lines than one, but can execute more stores and
dependencies. A region augmenting path or grouped repair can span all three
owner lines. The 24-slot permutation may also require a temporary for cycles.

The local two-survivor theorem excludes requested placement/removal. A full
deletion plus spill promotion can execute two quartet repairs, up to four
survivor transfers plus promotion, and charged spill traversal. The grouped
family has seven/eight direct-move insertion/deletion bounds; these are
endpoint movement optima within that family, not CPU optima across layouts.

On a coherent machine, modifying a line needs appropriate write permission;
its transfer cost depends on where the line is currently held and shared.
A new metadata word in an already writable line need not introduce a new
ownership acquisition, while another thread can make even a tiny shared
header expensive. Distinct written lines, store instructions and ownership
transfers must therefore be recorded separately. This run measured no such
coherence events. Stable native addresses preserve lifetimes under exclusive
ownership but do not remove allocation/free or concurrent reclamation work.

## 5. Publication changes the observation unit from line to atomic word

[P compatibility](../publication/COMPATIBILITY.md) requires a coherent decoder
at every admitted writer prefix, protected native lifetimes, complete fresh
atomic words and an accepted validated cover. With r distinct visited words,
the stated simple reader performs r first samples and r validations, retains
the address/sample pairs, and can retry. These are logical loads, not `2r`
cache misses. Plain racing SIMD accesses are not justified by this protocol.

A single-store commit that changes an answer must belong to both relevant
query covers; touching the same cache line in different words is insufficient.
Counts already used by all class queries could share a publication location.
A SIMD-first negative shortcut that skips counts removes that word from its
cover and cannot assume the same common-commit condition. Counts can also
repeat and intermediate relocations can invalidate an old
interval. Fresh stamps and a valid old/new decoder still need representation
and stores. A finite spare bit budget does not authorize ABA or wrapping under
a paused reader. No native concurrent implementation is claimed in this round.

## 6. Measurements constrain the interpretation, not the CPU laws

The source-bound [C1 results](../results/c1-native-small/summary.json) and
[census](../results/c1-native-small/0-u64-census.jsonl) show the limitation:
at 262,144 records the retained window eliminates 291,907 modeled migration
hash reads, yet grow is 107.442 versus 61.492 ns/insert and grown misses are
175.889 versus 20.362 ns/lookup. Its remaining filter width is one bit.
This is a measured complete-path reversal, not proof of its unique cause.

[C3 medians](../results/c3-native-compiled/summary.json), at 262,144 records:

| Mode | Reserved build ns/insert | Churn ns/pair | One reserve call ms |
|---|---:|---:|---:|
| Reference pointer | 311.896 | 868.955 | 10.654 |
| Compiled pointer | 94.183 | 278.932 | 4.718 |
| Explicit same-line bit | 46.124 | 92.650 | 4.053 |
| Free eager | 44.612 | 92.356 | 6.571 |
| Lean Swiss | 40.354 | 83.410 | 3.419 |

The [C3 manifest](../results/c3-native-compiled/manifest.json) binds 450 timed
rows and 90 later census rows to R3. The census reports 261,198 projected
main routes and 946 overflow hash reads for both future-bit controls, versus
262,144 native hash reads for eager growth. Compilation materially improves
this implementation; it does not remove the implicit control's build/churn
disadvantage. Ranges and raw rounds remain required: these are exploratory
medians, not universal ordering or individual service-tail measurements.

[The local three-bit experiment](../results/c3-local-three-bit/summary.json)
likewise gives 10.905 versus 1.446 ns/routed record at 4,096 tiles for general
permutation versus grouped counts. It measures repeated decode, not complete
growth. Its churn changes a supplied class on a repeated serial key, not a
fixed-hash dictionary trace; the class-interval query helper is not timed.

## 7. Necessary targets for the next representation

A claimed removed access needs observable route/filter information sufficient
to choose the same exact action. If two admitted states have identical
available observations but require different actions, more observation or
representation is necessary. This indistinguishability condition is semantic;
it is not a lower bound on CPU cycles or on one particular instruction set.

An effective new relation should remove an actual address dependency, make
independent work overlap, or reuse a word already needed by query and update
without adding greater repair/validation cost. A smaller encoding matters
physically when it changes real line support, working set or executed work.
It must retain full-key correctness, future refinement, overflow, complete
construction and publication obligations under equally capable controls.
The accepted proof target is a change in this complete cost object; elapsed
improvement must then be established by matched frozen-source measurements.
