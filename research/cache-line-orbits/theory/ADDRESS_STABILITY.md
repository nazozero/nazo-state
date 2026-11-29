# Native address stability and a conditional page-reclamation lower bound

Issue #34. This note separates a space cost forced by a declared native-object
contract from allocator retention that the present implementation may improve.
It is a small page-model proof, not an explanation fitted to the lifecycle RSS
results, a lower bound for every allocator, or a new-to-the-world fragmentation
theorem. No program or experiment was run for this note.

The distinction between virtual and physical compaction is established prior
art. [Powers, Tench, Berger and McGregor, *Mesh: Compacting Memory Management
for C/C++ Applications*, PLDI 2019, Sections 1–2](https://people.cs.umass.edu/~mcgregor/papers/19-pldi.pdf)
describes retaining object virtual addresses while combining compatible page
contents and changing whole-page mappings. It also identifies the obstruction
when each page retains an object at the same offset. The restricted arguments
below make the assumptions needed by this project explicit; they do not claim
to introduce those observations.

## 1. Four different quantities

Let the ordinary translation and resident-allocation granule be `P` bytes.
This is a page granule, not the prototype's 64-byte cache-line granule. A native
object occupies `b>0` bytes, is wholly contained within one page, and has the
same width and alignment requirements as the other objects in this model.
Each page has `k>=1` admissible nonoverlapping object slots. The same slot
capacity `k` is used for the compact comparator.

Ordinary translation in this model maps `(virtual page, byte offset)` to
`(physical frame, the same byte offset)` and returns the stored native byte.
It does not synthesize different object contents from a compressed frame or
from an extra object-specific decoding rule.

Distinguish:

1. **Live native bytes:** `b` times the number of surviving objects. Descriptor
   handles, allocator metadata, keys in separate allocations, and directories
   are additional quantities unless explicitly included in `b`.
2. **Nonempty virtual pages:** virtual address pages containing surviving
   object bytes. A stable native pointer normally fixes a virtual address.
3. **Distinct resident physical frames:** distinct `P`-byte backing resources
   used by those virtual pages at one instant.
4. **Process accounting:** observations such as RSS and PSS, which include
   other mappings and need not equal an inventory of unique backing frames.

In the following proof, stable address means the object's virtual interval
`[a,a+b)` remains unchanged for its surviving lifetime. It does not mean that
the operating system must retain the same physical frame number. Whole-page
migration can change physical locations while preserving virtual pointers.
The word "pinned" below means that a live object prevents a page from being
eliminated in the specified model; it does not assert an OS memory-locking,
DMA-pinning, or Rust `Pin` operation.

If a separate contract also fixes physical addresses, even that migration is
excluded for the surviving bytes. The prototype's pointer comparisons check
virtual addresses; they do not establish such a stronger physical-address
contract.

## 2. The ordinary private-frame model

The lower bound uses all of these assumptions:

- Initially, `N>=1` distinct virtual pages each contain `k` live native objects.
  They are full with respect to the declared `k` slots; `kb<=P`, so alignment
  gaps or a fixed unused suffix need not be called object bytes.
- A deletion adversary can observe this placement and choose which objects
  to retain. It deletes exactly `k-1` objects from each page. The surviving
  native virtual addresses cannot change.
- At the snapshot being bounded, every survivor's full native byte interval
  must be resident and immediately available through ordinary direct native
  reads. There is no fault-driven reconstruction, decompression, object-level
  translation, or caller-visible materialization before such a read.
- At that snapshot, the backing map on nonempty virtual pages is **injective**:
  each has a distinct private resident physical frame. This explicitly excludes
  physical aliases, shared-zero-page or identical-content deduplication, and
  copy-on-write sharing. An OS permission named "private" is not by itself a
  proof of this injectivity condition.
- Reclamation is at the `P`-byte granule. The model does not reclaim a fraction
  of an otherwise resident frame through compressed or sub-page backing.

The injection may change over time: replacing one frame by another is allowed.
The assumption concerns the number of simultaneously required backing frames,
not which original frames must remain allocated forever.

### Theorem 1: one survivor per page prevents page-count compaction

After the stated deletions, there are `N` live objects and exactly `N` nonempty
virtual pages. All `N` pages must remain directly readable. Under the injective
resident-backing assumption, at least `N` distinct physical frames, totaling
`NP` bytes, are required for these objects.

**Proof.** Choose one surviving object on each initial page. Its stable virtual
interval still intersects that page and no other page. Thus each of the `N`
original virtual pages contains live bytes. Removing its mapping or resident
backing would violate the stipulated immediate direct read. Injectivity maps
these `N` distinct pages to `N` distinct resident frames. Since each frame is
indivisible at this level, the required resident capacity is at least `NP`.
The original layout with its deleted slots free attains this page count. ∎

The virtual-page part does **not** need injective physical backing. It needs
only fixed virtual intervals and the stipulated direct-access availability.
Even if pages are swapped out or reconstructed later, the addresses of the
survivors still occupy `N` virtual page numbers; that weaker statement alone
does not establish `N` resident frames or any current RSS lower bound.

### Exact comparison with a compact layout

An ideal placement allowed to change the survivor virtual addresses packs
the same `N` fixed-width objects into

\[
Q_{\mathrm{compact}}=\left\lceil\frac{N}{k}\right\rceil
\]

pages. The ratio of the minimum frame count in Theorem 1's model to this
compact count is therefore

\[
\rho_{\mathrm{pages}}=
\frac{N}{\lceil N/k\rceil}\le k.
\]

It equals `k` when `k` divides `N`, and approaches `k` for large `N` at fixed
`k`. It is not exactly `k` for arbitrary `N`; for example, one survivor needs
one page even in the compact comparator. Choosing any positive multiple of
`k` for `N` gives the claimed worst-case factor `k`.

The ratio of resident frame bytes to actual live native bytes is a different
quantity:

\[
\rho_{\mathrm{payload}}=\frac{NP}{Nb}=\frac{P}{b}.
\]

When `P=kb`, this ratio is exactly `k` for every `N`. If alignment or a suffix
leaves unused bytes, use `P/b` and the declared capacity `k` separately.

The compact comparator relaxes the persistent native-address contract. It is
a counterfactual geometric storage optimum used to expose that contract's
cost, not a semantically matched performance competitor or a claim that every
pinned or self-referential native type can be relocated. Among layouts obeying
Theorem 1's same fixed addresses and backing restrictions, `N` frames are
already optimal.

## 3. Why ordinary page mappings alone do not imply the physical bound

"Page-granular mapping, all live bytes resident, no per-object remapping" is
insufficient to infer that every nonempty virtual page needs a distinct frame.
Whole-page aliases can preserve native virtual addresses.

Take two virtual pages `A` and `B`, each initially containing two equal-width
objects, with `P=2b`. Delete the second object of `A` and the first object of
`B`. The remaining object `x` is at virtual address `A+0`; `y` is at `B+b`.

| Virtual page | Live page offset | Required live contents |
|---|---:|---|
| A | 0 | x |
| B | b | y |

Create one physical frame `F` containing `x` at offset zero and `y` at offset
`b`, then map both virtual pages to `F`. All native virtual addresses and live
byte contents are preserved. Reads and independent writes to these two live
intervals address disjoint physical bytes. Only one resident frame is needed;
both virtual pages remain nonempty. No per-object address translation was used.

This is a quiescent machine-model construction, not an implemented allocator.
It pays for transferring contents, changing page mappings and safely publishing
them; subsequent allocation must respect the aliased free offsets. Those costs
are absent from a naive "free page" count. It is the kind of whole-page escape
that the injectivity assumption explicitly excludes. Counterexample F5 records
the same smallest nontrivial two-page/two-slot case.

### Theorem 2: an adversarial same-offset pattern can survive page aliases

Suppose instead that the slot geometry is common across the `N` pages and the
adversary retains the object at one common offset `r` in every page. Allow
whole-page remapping and sharing, but require normal translation to preserve
page offset. If the `N` surviving objects require **pairwise distinct native
byte strings** at `[r,r+b)`, at least `N` distinct resident physical frames are
still required for immediate direct reads.

**Proof.** If two of these virtual pages mapped to one frame, their common
offset interval would name exactly the same physical bytes. Both required byte
strings would then have to be equal, contrary to the premise. Every pair must
therefore have different backing frames. ∎

The content premise is real: there must be at least `N` valid distinct native
representations for the chosen object type. A `b`-byte representation has at
most `2^(8b)` byte strings, and a type may permit far fewer. We do not apply
this argument to arbitrary `N` identical immutable values or to zero-size
objects. The required distinctions must be in initialized native contents,
not merely unobservable padding. Equal read-only contents can share backing
if sharing is permitted.

A different sufficient premise is independent writable live intervals with
direct, non-faulting native writes and no remapping on the write path. Two
same-offset intervals cannot share bytes under that premise even if their
present contents happen to agree. Copy-on-write deliberately relaxes this
premise by introducing a fault and potentially a new frame on a later write;
mere mutability or direct **reads** alone is not enough to exclude it.

### A sharper fixed-offset snapshot bound

For this special one-survivor-per-page model, every page has the same `k`
nonoverlapping slot intervals and no other page-internal bytes that must be
preserved. Let `n_j` count survivors at slot offset `j`, for `j=0..k-1`, with
`sum(n_j)=N`. Under independent writable
bytes without faults or remapping to separate them on an access path, and
allowing arbitrary whole-page aliases in a quiescent snapshot, the minimum
frame count is

\[
Q_{\mathrm{alias}}=\max_j n_j.
\]

At least `n_j` frames are needed for slot `j`, because its different surviving
objects cannot occupy the same physical byte interval. For the matching
construction, number the objects separately within each slot class. Put the
`t`-th object of each class in slot `j` of frame `t`, and map its original
virtual page to that frame. Within each frame all live intervals have distinct
offsets, so they do not overlap. At most `max_j n_j` frames suffice.

This is a static existence and construction statement with no extra live
metadata inside the modeled pages. It does not bound copying, mapping-table
storage or maintenance, search, concurrent publication, or later allocation
costs. The
aligned-offset adversary gives `Q_alias=N`; balanced offsets can give the
compact count `ceil(N/k)`. An adaptive adversary observing full-page placement
is a stronger workload assumption than a fixed deletion trace independent of
the allocator's placement choices.

## 4. What moving handles does and does not buy

The current prototypes can reorder a fixed-width `Box<V>` descriptor, or move
that descriptor during directory growth, while its pointer value and native
pointee address remain unchanged. This regularizes descriptor relocation costs
and preserves non-Clone values. It does not consolidate the native objects'
pages: the `N` surviving pointees still occupy the same `N` virtual pages in
Theorem 1's deletion pattern.

Moving a handle is therefore compatible with the metric shortcut results and
also compatible with this native-page lower bound. Neither statement implies
the other. A cache-line-local directory can coexist with sparsely occupied
native storage. Allocation/free policy and native page geometry still belong
in the hardware cost objective.

There is also a contract difference between a movable owner descriptor and a
stable logical identifier whose target is allowed to change. Only the latter
can authorize payload relocation by updating the identifier's target. A raw
native address retained by a caller does not follow that target update.

## 5. Escapes, changed contracts and their costs

The following are changes to the model or workload, not a recommendation to
combine a conventional allocator with the data structure by default.

| Change | Which premise changes | Cost or obligation that remains |
|---|---|---|
| Relocate payloads between exclusive access periods | Persistent native virtual addresses are relaxed | Transfer actual payload bytes, update retained references or handles, and establish when outstanding borrows or pins permit relocation |
| Expose a stable logical handle and resolve its current target | A stable handle replaces a permanent native pointer | An access dependency or lookup, handle lifetime/version rules, and a rule preventing movement while a native borrow is usable |
| Move only directory Box handles | No native-page premise changes | Directory movement may become cheap, but sparse pointee pages remain subject to the bound |
| Share compatible whole-page backing | Injective backing is relaxed | Compatible offsets, content transfer, page-table footprint and updates, TLB effects, synchronization and allocation rules for aliased offsets |
| Use a smaller backing/translation granule | Page indivisibility changes | Finer mapping metadata and translation support; the lower bound must be restated using the real new granule |
| Compress, swap or reconstruct cold objects | Immediate residency/direct-read requirement changes | Reconstruction or fault latency, storage elsewhere, and a publication protocol before returning native access |
| Place objects by expected joint lifetime | The deletion pattern is restricted or predicted | Lifetime information, unused capacity across groups and the consequences of prediction errors; an unrestricted placement-aware adversary remains possible |
| Return completely empty backing pages promptly | No survivor prevents reclamation there | Allocation metadata still needs somewhere to live; release/reuse policy trades retention against future mapping, initialization and access costs |

Clearing, marking free, or logically discarding only the dead part of an
otherwise resident ordinary frame does not itself return that fraction of a
frame in this model. Sub-page physical reclamation or compression is a valid
escape, but it is a different backing mechanism and must be charged explicitly.

If a logically allocated object was never touched, is represented by shared
zero backing, or is not currently required to be resident, its stable virtual
address alone gives no current private-RAM lower bound. The theorem deliberately
requires initialized available native bytes at the snapshot. A CPU cache hit
does not by itself establish that every object byte satisfies that premise.

Objects crossing pages, variable sizes, larger allocation granules, and
allocator metadata sharing a page with user objects require a different
accounting model. They must not be hidden by selecting a convenient `k` after
seeing the RSS result.

## 6. Reading the current memory-lifecycle observations

The measurement contract is in `measurement/MEMORY_LIFECYCLE.md`; raw separate
process observations and their source binding are retained under
`results/memory-*.csv`, `results/memory-runs.json` and
`results/memory-source.json`. The experiment observes build, half deletion,
directory shrink, mixed-size reinsertion and final map drop, with stable
survivor addresses and native destruction counts checked.

Those observations do **not** establish Theorem 1's premise for the actual
allocator layout. The trace has 32-byte values, separate complete variable
length key buffers, and structure-dependent native node and directory sizes.
It does not establish that allocation pages began full with `k` equal-width
objects, that deletion left one object on every page, that no object crossed a
page, or that all relevant backing was unique and resident. No object-to-page
occupancy trace or unique-frame census was recorded by this lifecycle fixture.

The Linux kernel's [proc documentation](https://docs.kernel.org/filesystems/proc.html)
defines `smaps_rollup` as aggregate per-mapping statistics; its RSS and PSS
fields report residency and proportional accounting. Sharing, repeated
mappings and some larger-page configurations affect how those statistics
should be interpreted. They are not an allocator fragmentation certificate.

In particular, retained RSS after deletion can include capacity retained by
the directory, sparse pages still containing live objects, completely free
space retained by the allocator, allocation metadata, and unrelated process
memory. The measured differences do not separate those causes. The current
receipt must therefore not label all retention mathematically unavoidable.

After the map is dropped and all its native owners are destroyed, its survivors
are zero. This live-object lower bound then contributes **zero**: it cannot
explain remaining RSS as pages pinned by that map's surviving values. The
process still contains its retained checking buffers, runtime state and other
allocations, and its allocator may retain released storage. Such retention is
a process/allocator observation, not live map bytes and not, by itself, proof
of a leak.

An expired TTL owner that has not physically been removed is likewise different
from a surviving object whose address the contract still requires. A lazy
expiry policy may retain storage for implementation reasons. This theorem does
not convert that policy choice into an address-stability necessity.

The defensible separation is narrow: under the stated fixed-address, resident,
injective-frame premises, a page still containing a required native object
cannot be eliminated from the frame count. Pages containing no such object,
unneeded directory capacity, excess allocation metadata and retention policy
remain outside that proof and may be optimized while preserving the native
address contract. Whether the current implementation has any particular amount
of each category requires additional evidence, not a subtraction of requested
bytes from RSS.

## Scope and provenance

This is a restricted mathematical argument and two explicit mapping
constructions, not an executed page-remapping prototype. It adds no allocator,
reclaimer, publication mechanism or concurrency feature. The primary Mesh
paper and Linux proc documentation were opened on 2026-11-29. The existing
lifecycle data supply context and an observation format; they are not used as
evidence that the adversarial placement or the backing assumptions occurred.
