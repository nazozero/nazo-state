# Physical cost model for the frozen layout experiments

This document audits implementation costs at measurement freeze
`4282ab1429a7881bde9cec80fc1c1e56ab9e3963`. It introduces no source changes or new
measurements. Its numerical tables are algebraic calculations, not benchmark
results. The semantic baseline remains
`306d40af3cbf2fa591ddc7735064078ce2000903`.

**A 64-byte record group does not establish a one-miss lookup, compact storage
does not establish cheap mutation, and growth measurements do not isolate an
algorithmic lower bound.** The following accounting separates representation,
allocated capacity, source-level work and conditional cache-traffic models.
The measured contracts and timing boundaries are in [RUNBOOK.md](RUNBOOK.md).

## 1. What information must an exact dictionary retain?

For exactly `n` distinct keys from a universe of size `U`, with an arbitrary
independent `b`-bit value associated with each key, the number of possible maps is

\[
\binom{U}{n}2^{bn}.
\]

A fixed-length encoding covering every such map therefore requires at least

\[
I(n,U,b)=\left\lceil\log_2\binom{U}{n}+bn\right\rceil
\]

bits in its worst case, with `n` supplied as a parameter. Supporting multiple
sizes, updates and a particular representation can require additional state.
This counting argument concerns the supported state space; it does not promise
an efficiently accessible encoding. Quotienting and this exact-set information
bound are established prior art, discussed in Blandford and Blelloch's
[compact-dictionary paper, sections 1.1 and 2.2](https://www.cs.cmu.edu/~guyb/papers/BB07.pdf)
and [PRIOR_ART.md](PRIOR_ART.md).

For `U=2^64`, `b=64` and `n` much smaller than `U`, our own expansion gives

\[
\frac{I}{n}\simeq128-\log_2 n+\log_2 e
 -\frac{\log_2(2\pi n)}{2n}\quad\text{bits per entry}.
\]

At `n=1,048,576`, this is approximately **13.68034 bytes per entry**. It includes
both key identity and an arbitrary 64-bit value. It excludes allocator headers,
unused slots, capacity retained after deletion, concurrency, expiry and durable
state. The workload's successor values form a structured cycle; that particular
test dataset does not itself have the full independent-value entropy. The bound
applies to the dictionary's required capabilities, not to a claim about the
randomness of those generated values.

Let `y=mix(key)` and let `B=2^p` be the primary page count. Retaining the logical
home `y mod B` through position leaves the exact residue `q=y>>p`. This is
injective only while logical home is recoverable. A borrowed lane recovers it as
`physical_page XOR owner`; omitting that owner would lose one bit of origin
information. Allocating the directory and its empty slots is part of the cost of
using position as information. These are the actual identities reconstructed
by [`LayoutMap::grow`](src/pages.rs), rather than probabilistic fingerprints.

## 2. Exact reserved-space accounting

`reserved_bytes()` counts requested owned storage, including the inline map
object. It does not count allocator bookkeeping, allocator rounding, recursive
heap allocations owned by payloads, the workload generator, RSS or transient
resize peaks. A blank measurement for a control means its comparable allocation
account was unavailable. It must not be treated as zero. The implemented formulas
are in [`pages.rs`](src/pages.rs), [`rank.rs`](src/rank.rs) and the
[`Swiss` control](src/main.rs).

Define `H_P=size_of::<LayoutMap<P>>()`, `A_H(T)` as hashbrown's reported backing
allocation for table `T`, `H_R=size_of::<RankMap<V>>()`,
`H_G=size_of::<Page<V>>()`, and `s=size_of::<Entry<V>>()`. Then:

| Structure | Reserved bytes reported by the implementation |
| --- | --- |
| Packed or word pages | `H_P + 64*B + A_H(overflow)` |
| Rank map with `P` pages | `H_R + P*H_G + sum_i(4*starts_capacity_i + s*entries_capacity_i)` |
| Hashbrown control | `size_of::<Swiss>() + A_H(table)` |

Actual `size_of` values and vector capacities are used, not nominal field sums.
Rust field size, alignment and padding are distinct; the language does not give
an arbitrary generic Rust struct a universal packed layout. See the
[Rust type-layout reference](https://doc.rust-lang.org/reference/type-layout.html).

### Primary capacity and power-of-two rounding

Both page representations choose

\[
B=2^{\lceil\log_2\max(256,\lceil n/3\rceil)\rceil},\qquad
C=4B,\qquad\alpha=n/C.
\]

`alpha` is the requested key count divided by primary slots; the actual primary
occupancy is `(n-overflow_len)/C`. With identical operations, packed and word
pages have the same page size, capacity policy and lane-placement policy. Their
space comparison is a layout-cost ablation, not a claim that the word form
compresses more bytes.

The hashbrown control uses a 16-byte `(u64,u64)` slot. On the frozen x86-64
configuration its control group is 16 bytes. Its backing-allocation formula for
these large tables is `17*C_H + 16` bytes, where `C_H` is its bucket count. This
follows from `TableLayout::calculate_layout_for`, `capacity_to_buckets` and the
SSE2 group definition in hashbrown 0.17.2; the runtime uses `allocation_size()`.
The source provenance is [PRIOR_ART.md, S2](PRIOR_ART.md#s2-hashbrown).

For the selected sizes, `C_H=C`; this equality is a consequence of the two
capacity rules at these particular points. It is not a general equal-capacity
guarantee for arbitrary requested sizes.

| `n` | Page count `B` | Nominal `alpha` | Primary page bytes, excluding header and overflow | Hashbrown backing bytes, excluding header | Information bound, approximately bytes/entry |
| ---: | ---: | ---: | ---: | ---: | ---: |
| 4,096 | 2,048 | 0.50 | 131,072 | 139,280 | 14.68011 |
| 65,536 | 32,768 | 0.50 | 2,097,152 | 2,228,240 | 14.18032 |
| 786,432 | 262,144 | 0.75 | 16,777,216 | 17,825,808 | 13.73221 |
| 1,048,576 | 524,288 | 0.50 | 33,554,432 | 35,651,600 | 13.68034 |

Before overflow, the primary pages save roughly one byte per allocated slot
relative to this control, not eight bytes per live key. At equal `C`, total page
storage wins only if

\[
A_H(overflow)<C+16+H_{Swiss}-H_P.
\]

For large tables, the main term is `A_H(overflow)<C`. If the overflow has `M`
buckets, its own backing array costs approximately `17*M` bytes. Capacity
rounding and retained deleted capacity therefore matter even when the overflow
contains relatively few live keys. The primary page allocation alone is not the
map's memory result.

### Which bits occupy a page?

The source asserts both page types have size and alignment 64.

| Representation | Fields within the 64 bytes | Interpretation |
| --- | --- | --- |
| Packed page | 32 value bytes, 28 residue bytes, 1 occupancy byte, 1 ownership byte, 2 explicit padding bytes | Four exact residues of at most 56 bits; only four bits in each bitmap are used. |
| Word page | Four 8-byte certificates and four 8-byte values | `certificate=(q<<2) | 2 | owner`; zero denotes vacancy. |

At the current minimum `p=8`, the word representation can encode every required
residue. At larger `p`, neither prototype tightens its stored residue width as
the mathematical quotient gets shorter. The word form spends the available bits
on ordinary word comparisons and occupancy/origin state; the packed form
reconstructs a residue from seven bytes. The source expresses different work,
but no assembly inspection or instruction/branch-count measurement was performed
for this document. SIMD execution and branch-prediction explanations cannot be
inferred solely from these Rust expressions. Both layout implementations use
static generic dispatch. See [`PackedPage`, `WordPage`, `PageStorage`](src/pages.rs).

## 3. An overflow model with explicit assumptions

For a fresh insertion-only table of fixed capacity, assume uniform independent
home labels. Then a single page occupancy is modeled by
`X ~ Binomial(n,1/B)`, and a paired group's occupancy by
`Y ~ Binomial(n,2/B)`. Each pair is a disjoint eight-slot group, not two
independent alternative buckets; see the reduction in
[PRIOR_ART.md](PRIOR_ART.md#h2-reduction-a-paired-page-is-an-eight-slot-super-bucket).

Expected overflow fractions in that model are

\[
f_4=\frac{B\,\mathbb E[(X-4)_+]}{n},\qquad
f_8=\frac{(B/2)\,\mathbb E[(Y-8)_+]}{n}.
\]

For Poisson approximation with capacity `c` and `lambda=c*alpha`, use

\[
\mathbb E[(Z-c)_+]
=\lambda\Pr[Z\ge c]-c\Pr[Z\ge c+1].
\]

Evaluating this finite-tail expression gives the following **model estimates**:

| Nominal load | Four-slot overflow fraction | Paired eight-slot overflow fraction |
| ---: | ---: | ---: |
| 0.50 | 3.7571% | 0.8407% |
| 0.75 | 10.6452% | 5.2337% |

These percentages are not measured results, guarantees of the deterministic
mixer, or an IID claim about the five generated layouts. A finite universe with
distinct uniformly sampled keys has sampling-without-replacement corrections.
Deliberately chosen keys can violate the home-distribution assumption entirely.

The formulas also do not describe arbitrary churn. Removal does not promote
old overflow entries into newly vacant primary lanes. The source has a verified
five-collision witness: remove the four primary entries and the only remaining
entry is still in overflow. Thus all live entries can reside in overflow even
when the primary directory is nearly empty. Overflow capacity also survives
removal. `rotate` exposes changing key homes; repeatedly removing and reinserting
one identical key does not cover every such maintenance history.
See [`overflow_does_not_automatically_refill_primary_holes`](src/pages.rs).

## 4. What a cache-line layout does and does not imply

The environment exposes 64-byte lines, 48 KiB L1D, 2 MiB L2 and 260 MiB L3.
Cache sharing, physical topology, frequency control, quotas and exclusive access
were not verified. Hardware cache-miss, cycle and instruction counters were
unavailable. These are recorded environment observations in
[provenance/host.json](provenance/host.json), not assumptions that the complete
reported LLC is dedicated to the benchmark.

Since each primary page is 64-byte aligned and 64 bytes long, its metadata and
four values occupy one modeled line region. A home hit needs no second primary
page to find its payload. A paired lookup checks the partner only after the home
search fails, and then consults overflow if both fail. Address computation and
source control flow do not establish how speculation, cache state or prefetching
execute those accesses. [`LayoutMap::location` and `get`](src/pages.rs)

For uniformly queried successful keys, let `o` be overflow count and `b` borrowed
count. Counting distinct primary line regions referenced by the source gives

\[
\text{unpaired}=1,\qquad
\text{paired}=1+\frac{b+o}{n}.
\]

An absent lookup examines one primary region unpaired or two paired, then the
overflow table. This count excludes the map header, query bytes, overflow
metadata/data, page tables and hardware prefetches. A hot region might cause no
lower-level transfer; the expression is not a cache-miss counter or a latency
formula.

Swiss-style lookup instead filters a compact control group before loading
candidate records. A negative query can stop without loading a payload. This is
the documented metadata-first design, not an omitted cost in the control.
[Abseil design note](https://abseil.io/about/design/swisstables)
Under a simplified cold-line model, co-locating four values with exact residues
can bring unused value bytes into cache on a miss; separated metadata can reuse
one region across more keys. Conversely, a hit can require a control access and
a subsequent record access. Alignment, false tag matches, probe count and
residency determine actual transfers. Neither layout has an unconditional
one-transfer advantage.

The rank map has a different dependency structure: page metadata supplies vector
pointers, bitmap rank selects a descriptor, descriptors delimit an entry range,
and binary search selects the value. Several relevant addresses depend on
preceding loads. A cache-resident descriptor or empty group can change the path
substantially. Source evidence supports this dependency description, not a fixed
number of DRAM misses. [`Page::position`, `bounds`, `rank`](src/rank.rs)

## 5. Independent queries and a dependent chain answer different questions

The `hit` loop supplies the next key independently from a query array. Multiple
outstanding accesses may overlap. `dependent-hit` obtains its next key from the
actual previous lookup result, preventing that inter-lookup independence. Both
touch and accumulate actual payload values through the same generic harness.
The latter still includes hashing, loop work, Option processing and checksum
work; it is not an isolated measurement of the memory subsystem.
[`execute`](src/main.rs)

For a conditional bandwidth model, transferring `Q` bytes through a bottleneck
with sustainable bandwidth `W` requires at least `Q/W` time. For a dependency
path with serial service times `L_1,...,L_d`, the path cannot finish before their
sum. Independent queries can overlap different paths; they cannot remove the
total work. No `Q`, `W` or `L_i` was measured here, so these relations organize
the experiment rather than predict its timings. The distinction between
streamed inverse throughput and dependent latency is also relevant to
[PtrHash's batched static-mapping results](https://drops.dagstuhl.de/storage/00lipics/lipics-vol338-sea2025/html/LIPIcs.SEA.2025.21/LIPIcs.SEA.2025.21.html);
those results do not establish this mutable dictionary's performance.

The permanent workload vectors contain `64*n` bytes of logical array elements:
keys, insertion pairs, query keys, expected values, misses and rotation pairs.
They are intentionally outside `reserved_bytes()`. Which vectors are accessed
inside the timer depends on the scenario. Comparing only table bytes with a
cache size therefore does not classify the complete benchmark working set as
cache-resident or cold. Allocation, active working set and transferred bytes are
three different quantities. [`Workload`](src/main.rs)

## 6. Allocation and initialization are physical implementation costs

`LayoutMap::with_capacity` creates `vec![P::default(); B]` and converts it to a
boxed slice. Both page types contain initialized scalar arrays; the source
materializes the full default page representation, including unused value
positions. Even a zero-capacity request allocates 256 pages: **16 KiB before the
map header**. The benchmark constructor is outside the growth timer, and
`initial_reserved_bytes` exposes this floor. [`with_capacity`](src/pages.rs),
[`trial` timing boundary](src/main.rs)

Hashbrown 0.17.2 allocates storage for its element slots and control bytes, then
`fallible_with_capacity` initializes the controls with `fill_empty`; it does not
default-construct the unused `(u64,u64)` payload slots. A capacity-zero table uses
the empty representation. This difference is explicit in
[`RawTableInner` and `TableLayout`](https://github.com/rust-lang/hashbrown/blob/f5c588ae047169f30474a541668cc1a57cab2650/src/raw.rs).

**Consequently, slower page growth cannot establish that quotienting or a
64-byte bucket inherently grows more slowly.** Eager page initialization is a
concrete implementation difference. Other differences include reconstruction,
scanning, scattering and overflow rebuilding. The current experiment does not
separate their contributions.

The extent of initialized representation is not a measured DRAM-write count.
Compiler elimination, bulk initialization, allocator reuse and operating-system
page commitment can change the actual instructions and traffic. No disassembly,
allocator trace or matched initialization ablation was collected here. Removing
initialization also requires preserving Rust's initialized-value invariants;
reading an uninitialized typed payload is not a valid optimization.

Rank pages initially own two empty vectors and a bitmap. Entries and group
descriptors allocate as they become needed; each populated page can own two
separate backing allocations. The directory does not itself inline all values.
Its count of per-page buffers, spare capacity and subsequent reallocations must
be charged even though individual values do not require separate allocations.
[`Page::new`, `Page::insert`](src/rank.rs)

## 7. Growth bytes, transient capacity and pauses

At a primary growth from `B` to `2B` pages, the source creates a new `128*B`-byte
page representation while the old `64*B` bytes are still needed. At that point
simultaneously live primary allocations total **`192*B` bytes**, before headers
and old/new overflow storage. This is 1.5 times the new primary allocation.
`reserved_bytes()` after the operation does not report this peak.
[`LayoutMap::grow`](src/pages.rs)

Growth scans every old page and its four lanes, reconstructs each occupied
mapped identity, and places its value again. Old overflow entries are also
reinserted. No original user-key hash needs to be recomputed for these page
records, but all live entries still require routing and movement. The primary
scan costs scale with `B`, not merely with live entries when the directory is
sparse. New overflow may itself reallocate while the old overflow remains
live. Exact total peak storage needs lifetime-aware allocation accounting.

For zero-request-capacity growth ending at `B_f` pages, where
`B_f=256*2^r`, the page representations allocated during timed doublings span

\[
64\sum_{i=1}^{r}256\,2^i=64(2B_f-512)
\]

bytes. This excludes the 16 KiB initial page allocation outside the timer,
record reinsertion writes, old scans, overflow allocations and allocator costs.
It is a source-level initialization-extent calculation, not measured traffic.
For example, ending at `B_f=524,288` spans 67,076,096 bytes of newly initialized
primary representations during those doublings, in addition to insertion work.

The global growth trigger is `n=3B`. Immediately after doubling, nominal primary
load is approximately 3/8; immediately before the next doubling it approaches
3/4. The measured average insertion cost therefore includes transitions across
loads and resize pauses. It is neither steady-state insertion latency nor a
per-operation tail distribution.

Rank growth creates a new directory, moves entries into new per-page vectors,
then sorts each destination page and rebuilds its group descriptors. Its stated
bound is `O(n + sum_i m_i log m_i)` work, with `m_i` entries in destination page
`i`. Old entry buffers are consumed page by page; new vectors can reallocate
while being populated. There is no justified universal 1.5-times payload peak
for this path. The peak is the maximum, over time, of old live buffers, new
buffers, directory headers and any transient reallocation storage.
[`RankMap::grow`, `finish_rebuild`](src/rank.rs)

## 8. Generic native values retain ownership, not cost-free movement

`RankMap<V>` stores native `V` directly inside `Entry<V>`. Lookup borrows that
value without serializing or cloning it. Insertion, deletion and growth still
move entries. For page length `m`, inserting at position `j` logically moves
`m-j` existing entries; removing at `j` moves `m-j-1`. With entry stride `s`,
these correspond to `(m-j)*s` and `(m-j-1)*s` moved object bytes before
reallocation and descriptor maintenance. Actual hardware traffic can be lower
through cache reuse or higher through line effects; this is an object-movement
model. [`Page::insert` and `remove`](src/rank.rs)

There are at most 64 group offsets per page, but the number of entries in a page
is not bounded by 64. New groups shift offsets, and mutations update the offsets
after the affected group. Existing-group lookup searches its exact residue
range. The bitmap removes absent groups from the descriptor array; it does not
remove payload shifts or group-offset work.

The standard `Vec` contract provides contiguous element storage, permits spare
uninitialized capacity and does not guarantee a particular capacity-growth
factor. `insert` and `remove` shift later elements. Therefore actual capacities
are recorded, rather than assuming every vector always doubles or claiming its
allocated bytes equal its length. This uses the stable API guarantees in the
[official Vec documentation](https://doc.rust-lang.org/std/vec/struct.Vec.html)
(the live page identified itself as Rust 1.100.1 when inspected; the experiment
compiler is independently pinned to 1.100.0).

For `V=[u8;256]`, moving a native value includes its inline bytes. For `V=Vec<u8>`
or `Box<T>`, an entry move transfers the ownership header/pointer; dereferencing
the payload can add another access and its separate heap allocation is excluded
from the current `reserved_bytes()` formula. Values with stronger alignment can
increase stride and padding. Generic support is demonstrated by ownership/drop
tests, but the timing matrix uses `u64` values and proves no large-payload
performance result. Neither page dictionary provides stable addresses across
mutation; ordinary `&mut self` exclusion protects outstanding borrows.

## 9. Worst-case concentration and retained storage

`mix` is bijective over complete 64-bit keys, so distinct keys have distinct
complete mapped identities. It is deterministic and invertible, however, and
its truncated routing bits can be chosen adversarially. Selecting
`key=unmix((q<<p)|home)` concentrates keys in one primary home. Four slots, or
eight paired slots, then fill and later entries go to overflow. Appropriate
additional mapped-bit constraints can also cluster the overflow's initial
buckets and control tags. Full-hash injectivity does not imply uniformly
distributed probes or adversarial constant time. The same non-keyed-hash
limitation is explicit for the common-hasher controls.
[`mix`, `unmix`](src/lib.rs), [`collision tests`](src/pages.rs)

Under such concentration, page lookup can inherit linear worst-case overflow
search, and repeated insertion can accumulate quadratic probe work. Rank lookup
within one group retains binary-search comparisons, but insertion/removal can
move a linear number of entries in that one page; growth can require sorting a
large page. Neither candidate has demonstrated a distribution-independent
constant-time update bound. The rank representation also explicitly checks its
`u32` offset limit rather than silently truncating it.

Neither candidate implements shrinking. Page arrays, overflow tables and rank
vector capacities can remain large after deletion. The information bound for
the current live `n` does not bound retained allocation from earlier histories.
Reporting bytes/live-entry near an empty state without its history would hide
this distinction. This is an unresolved space-management policy, not a property
that can be inferred away from successful lookup tests.

## 10. Connection to the state engine

The baseline's native record includes a cached hash, exact key, value and
`Option<Instant>` deadline; its store also has aligned shard locks and expiry
bookkeeping. A read takes the selected shard lock and applies the live-record
check. Those are actual semantics and representation costs in
[`src/store.rs`](../../src/store.rs). Their sizes must be measured for the actual
types; the integer page model cannot substitute an assumed generic record size.

The prototypes do not implement TTL, concurrent reclamation, transactions,
callback-panic staging or durable publication. The baseline and concurrent-map
rows remain separate context tiers. A future engine integration must preserve
those obligations and repeat the measurements; subtracting their costs from a
single-thread lookup table would not establish equivalent engine performance.

The present model supports concrete follow-up questions: whether a matched
initialization strategy changes growth results; whether overflow promotion or
different pooled capacity pays for its mutation work; whether rank-page capacity
and descriptor allocation can be reduced without increasing dependent access;
and whether a candidate survives native payload sizes beyond `u64`. These are
discriminating experiments, not optimizations justified by the model alone.
