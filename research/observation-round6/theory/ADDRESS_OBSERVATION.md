# Native addresses as already-read routing observations

## Direction correction: necessity precedes representation

The user clarified during this round that originality and forced unification
are not objectives. The objective is the lowest necessary work and strongest
measured complete-path performance. Existing structures should be retained when
they already meet that objective. This document preserves a bounded experimental
candidate; it is **not** the chosen architecture or a requirement to add an arena.

In particular, a native non-Clone `V` does not require a stable address. The
ordinary `get(&self) -> &V`, `insert(&mut self, ...)`, `remove(&mut self, ...)`
contract permits moving native values between exclusive operations. An inline
Swiss table therefore meets that contract without a per-record allocation,
color metadata or arena. Compare the candidate against that shorter path before
assigning any value to its stable-address property. `SEMANTICS_AND_COST.md`
separates user-required semantics from additional promises.

Issue #34, sixth round. Parent: `b2d44bb17dd83dab6396c24504306b1cb71eec11`.
This is a new **project hypothesis and exact construction**, not a claim that
address-encoded metadata or segregated allocation is new. The source review at
the end gives direct antecedents. The mathematical result identifies a removed
native-node dependency, its allocation cost, and its finite validity window;
the measured complete-map comparison determines whether that trade is useful.

## 1. Change allocation, not the order of owning handles

The fifth-round pointer family encoded route bits by ordering unrelated native
addresses. Its controller had to rank and repair those orders. Here each newly
allocated native object's **actual address** is constrained when its hash is
already known. Owning handles in the map may then occupy any free slot, without
permutation decoding, class counts, survivor moves, or a separate Locator.

Let the native object contain a cached full hash, arbitrary `K: Hash + Eq`, and
native `V` with no `Clone` requirement. Let `s=2^a` be at least both the native
object size and alignment (and at least one). Choose `d=4`, `M=2^d=16`, and a
slab with `L=512` slots. Allocate each slab at an address divisible by `M*s`.
The slot at index `j` has address

`p = base + j*s`, with `0 <= j < L`.

Its color is

`color(p) = (p >> a) & (M-1) = j mod M`.

Thus every slab has exactly `q=L/M=32` slots of each color. This is ordinary
valid allocated memory, not a modified tagged pointer. The original pointer
retains its provenance and is directly dereferenceable; its integer address is
used only for classification. Integer arithmetic does not manufacture a new
pointer. Slab sizes/alignments and multiplication must be checked for overflow
before allocation, and Rust's `Layout` validity limits still apply.

Freeze a routing origin `b0` when the map's initial capacity is chosen. Allocate
record `k` in a free slot with color

`c(k) = (h(k) >> b0) & 15`.

An ordinary class free-list is sufficient. Empty native slots may hold free-list
links; a live slot must hold exactly one initialized `Node<K,V>`. Do not use the
same bytes concurrently as a live node and a free link.

The proposed complete-map tile has 16 arbitrary owner slots, a 64-byte header,
and 128 bytes of owning handles on the measured 64-bit target. Query tags are
15 high hash bits. The 64-byte header also has room for one 64-bit explicit
route control (four bits for each of 16 owners) and a spill head. Exact Rust
layout and emitted instructions are implementation evidence, not assumptions
proved by this document.

## 2. A migration route factorizes through the pointer already read

The outer route at width `b` is the lower `b` bits of the cached full hash.
For a doubling with `b0 <= b < b0+4`, the required child bit is

`split(k,b) = (h(k) >> b) & 1`

`           = (color(p(k)) >> (b-b0)) & 1`.

**Theorem A (address-sufficient split).** Under the allocation invariant above,
every main or spill record with a handle `p(k)` has the exact child route
determined by that handle's address and the current width. No native full-hash,
full-key, payload, relative pointer order, or separately stored per-record route
field is needed to determine that child bit inside the four-bit window.

**Proof.** Alignment removes the base contribution to address bits
`a..a+3`, so those bits are the slot color. Allocation makes that color equal
to full-hash bits `b0..b0+3`. Selecting position `b-b0` therefore gives exactly
hash bit `b`. Copying an owning handle leaves its address and color unchanged.
The low `b` bits of the old tile plus this child bit give the next tile. QED.

The same formula applies to spill pointers, but following a spill linked list
may already require a node access to obtain its `next` pointer. Removing a
logical hash-field read on that path does not establish a removed cache miss.
The clean dependency removal is on an existing main owner handle whose node
otherwise need not be read during migration.

**Theorem B (completed-operation closure).** Allocation of a new record in its
color; moving only its owning handle; deleting its exact slot; replacing `V` at
an unchanged key; and capacity changes that preserve native allocations maintain
the address-route invariant. None requires moving an unrelated native record or
reordering a group of owning handles solely to repair the color code.

**Proof.** Allocation establishes the invariant. Handle movement changes no
native address or hash. Deletion removes one instance and returns its slot to
the same color class. A value update changes neither key/hash nor address.
Induction over completed operations gives closure. QED.

Key mutation that changes the hash while keeping the record installed is not an
admitted operation. Full-hash collisions allocate distinct same-color slots;
the route theorem does not identify them. Exact native `Eq` remains mandatory.

## 3. Filter information is independent; the routing window is finite

For a `w=64` bit hash, the query tag is `T(h)=h >> (w-15)`, using bits `49..63`.
If outer routing and colored bits lie below bit 49, an absent query and resident
with independent uniform remaining bits have match probability `2^-15`,
conditioned on the current outer tile. Color consumption does not consume any
of those 15 bits. This is the specific difference from the fifth-round retained
window, where growth consumed the very bits used by the filter.

The expected number of false candidates among `n` residents is then `n/2^15`,
subject to the same non-adaptive admission and independence assumptions. It is
neither an adversarial guarantee nor a cache-miss count. Full-hash collisions
can make all candidates survive, and full-key work must be charged.

For outer width `b > 49`, the top-bit filter overlaps routing; its remaining
independent width is at most `min(15,64-b)`. A complete implementation should
not silently extrapolate the fifteen-bit expectation to impossible or extreme
capacities. For the declared four-bit construction, require `b0+4 <= 49` when
claiming complete independence throughout that colored window.

At `b < b0` or `b >= b0+4`, the prototype obtains the child bit from the node's
cached full hash. The same native address can survive any later resize, but it
does not provide arbitrary new hash bits. There is no hidden address recoloring
or claim of indefinite read-free migration. Shrink can always derive a parent
from the old tile index; merges still need room and may create spill.

**Finite-observation obstruction.** Condition on an address color and every
other accessible field except the native hash. If two permitted hashes differ
in a later required child bit, an address-only splitter sees the same color and
cannot distinguish them. It must observe another field, enlarge the permitted
query cover, replicate candidate support, or change the representation. Keeping
the native address stable rules out silently moving the object to recolor it.

## 4. Exact allocation capacity and the history that must not disappear

Let `n_c` be the live population of color `c`. With `S` slabs there are exactly
`q*S` slots of each color. A placement exists if and only if

`S >= max_c ceil(n_c/q)`.

Consequently the minimum slab count **if arbitrary placement of native objects
is permitted** is `S_min=max_c ceil(n_c/32)`. A construction attains it by
assigning each color's objects to its slots in those `S_min` slabs. This formula
is a capacity theorem, not permission to move a live non-Clone object that has
an outstanding stable-address contract.

**Theorem C (exact grow-only allocator history).** Start with `S0` empty slabs.
Allocate a new complete slab only when an insertion's color has no free slot;
return deleted slots to that color; never release slabs. After time `t`,

`S(t) = max(S0, max_(u<=t,c) ceil(n_c(u)/32))`.

**Proof.** Initially the formula holds. Deletion changes neither the slab count
nor a historical maximum. An insertion needs a slab exactly when its resulting
color count exceeds `32*S`; it then exceeds by one and one new slab suffices.
This raises both sides by one. All other insertions change neither side. QED.

The reserved native-slot bytes are exactly `512*s*S(t)`, excluding allocator
headers, the slab vector, free-list heads, and the map directory. Live native
payload size is a different quantity. RSS/PSS are different again: allocation,
page touching, allocator retention and operating-system backing affect them.

For a current uniform population `N` without a larger history, rounding aside,
capacity can approach `N*s`. If all `N` hashes have the same color, it approaches
`16*N*s`. The latter is a real full-hash-collision counterexample, not a reason
to weaken collision correctness. The uniform allocator control has no such
per-color quota; its grow-only exact formula is instead

`S_uniform(t)=max(S0, max_(u<=t) ceil(N(u)/512))`.

Deletion does not erase historical cost. For example, create two slabs using
33 color-zero records, then leave one live record in each slab. The current
capacity lower bound is one slab, but neither slab is empty and reclaiming one
requires moving a surviving native object. Even an empty-slab release policy
cannot in general attain `S_min` while honoring stable native addresses.

## 5. Ownership, publication, and fair causal controls

The sequential ownership contract is:

1. Each initialized native slot has one owning table location (main or spill).
2. A table migration transfers that ownership; it never clones `K` or `V`.
3. `get` borrows through the map. Safe exclusive mutation cannot coexist with
   such a borrow. On removal, moving `(K,V)` out ends this native slot's
   identity; recycling follows only after that move is complete.
4. The map drops every still-initialized slot exactly once before deallocating
   its slabs. Spill promotion must transfer, not duplicate, ownership.
5. Allocation failure and user `Hash`/`Eq` panics must not leave a slot both
   initialized and present in a free-list or create duplicate owners.

These are requirements to verify in Rust, not a substitute for auditing unsafe
code. The integer color is not a generation or a reclamation capability.
Address reuse after deletion creates ordinary ABA risk under concurrency. P's
publication protocol must protect the native allocation and the entire current
query interpretation. One pointer word couples identity and future route, but
tag/owner agreement, spill links, resize interpretation, and lifetime remain.

The causal comparison must include all of:

| Control | Allocator | Child route in window | Purpose |
|---|---|---|---|
| Address observation | Colored | Already-read native pointer | Candidate |
| Same-layout explicit | Same colored allocator | Four bits/owner in header | Isolate pointer-derived route versus explicit metadata |
| Same-colored eager | Same colored allocator | Cached native full hash | Isolate the removed native dependency |
| Uniform eager | Uncolored slots of same stride/slab size | Cached full hash | Charge color fragmentation and allocation policy |
| Native Swiss (boxed/arena control) | Declared matching stable native ownership | Its own correct route | Layout/ownership ablation |
| Inline native Swiss | Native `K,V` directly in the table; no address-stability promise | Its own correct route | Strong comparator for the actually required non-Clone borrowing contract |
| Frozen Baseline | Its published semantics | Its implementation | Whole-engine context, not a pure layout ablation |

The explicit mode has 64 bits for sixteen four-bit colors; it must not be made
artificially weak by recomputing them from native nodes. Its allocation history,
node stride, key/value handling, tile capacity, load factor and spill policy
must match the candidate. An explicit word in an already loaded header may be
cheaper than pointer extraction; only actual code and timed complete paths can
decide. The address construction's goal is removal of a dependency and route
maintenance work, not fewer declared metadata bits.

## 6. Prior-art boundary

- Gregory J. Duck and Roland H. C. Yap, [Heap Bounds Protection with Low Fat
  Pointers](https://www.comp.nus.edu.sg/~tsunami/papers/lowfat-cc16.pdf), CC 2016,
  explicitly uses allocation regions to encode recoverable metadata in ordinary
  native addresses. This precludes claiming native-address metadata encoding,
  direct dereference without untagging, or a special allocator as new principles.
  The [authors' implementation](https://github.com/GJDuck/LowFat) documents the
  region layout. Our route-color invariant is a different scoped use, not a
  discovery of that underlying technique.
- [Index-aware allocator research](https://www.cs.tau.ac.il/~mad/publications/ismm2011-CIF.pdf)
  controls address placement to affect cache indexing. The present color is
  defined in virtual address bits and encodes a hash route; it must not be
  mistaken for control over physical cache colors or proof of fewer conflicts.
- Tang, Mai, Kuszmaul and Conway, [Succinct and Fast Tiny Pointer Hash
  Tables](https://www.vldb.org/pvldb/vol19/p2168-tang.pdf), PVLDB 19(9), 2026,
  and [author artifact](https://github.com/Xilinion/TinyPtr), provide practical
  tiny pointers, quotienting, cache-line-oriented flattened tables and dynamic
  resizing. Compact pointer-assisted dictionaries and cache-line layouts are
  therefore established antecedents, not an originality claim here.
- The prior fifth-round explicit, grouped and permutation families remain
  available controls. This construction specifically changes the native
  allocation family to remove order repair; it is not evidence against all
  implicit physical encodings or a generally faster dictionary.

The new contribution claimed for this research checkpoint is the explicit
address/route/ownership invariant, its finite closure and exact history-sensitive
fragmentation law, together with a full-path test of that different physical
cost trade. Broader novelty requires further independent literature review.
