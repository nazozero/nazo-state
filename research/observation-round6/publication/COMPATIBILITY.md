# Query observations, transported expiry evidence and native publication

Status: sixth-round conditional derivation and finite sequential verification.
The new dictionary does **not** gain TTL, concurrent publication, borrowing
permissions or persistence merely by satisfying these equations. No concurrent
dictionary or performance result is asserted in this file.

## 1. Exact inherited boundary

Remote issue bodies/comments were reread during this continuation. Their latest
fixed checkpoints agree with the read-only local copies:

| Track | Fixed checkpoint | Relevant accepted result |
| --- | --- | --- |
| Q, #34 | `b2d44bb17dd83dab6396c24504306b1cb71eec11` | Arbitrary exact keys, native stable owners, sequential growth/shrink; implicit controllers remain expensive |
| P, #33 | `94f52885509d9a7ae08798ee3c8f7d790ca2bac7` | C4 death partition removes the birth OwnerMap; acquisition and historical permissions remain necessary |
| F, #37/#42 | `1913b57fa0e561acf9b83e95c1f75e26e9434886` | Sound one-sided expiry gates; relocation law and paid fresh-key controls |

#35 is a formal-hardware admission issue, not F's engine implementation issue.
Its latest comment points to F's checkpoint above. It still records missing
physical reservation/PMU evidence. The implemented P source remains
`d48efac4d9cd8680fefe8e925ee2285ef158db4e`; its disjoint-publication frontier is
conditional **unimplemented** theory. F's measured source remains
`a1d8df5bbb353763d6b5a298525d4c63bb06053f`.

F already proves the exact-arrival rule

\[
E'_g=(E_g\setminus D_g)\uplus I_g,\qquad
L'_g=\min(L_g,\min_{x\in I_g}\phi_g(d_x)).
\]

It retains all authoritative native deadlines. Unknown survivor minima need no
upward repair, but exact native scans restore precision. Q's previous adaptive
release-prefix proof already states the single-writer/no-repeat/atomic-word/
protected-lifetime premises for a validated query cover. Neither theorem is
being reproved as a new discovery here.

The new question is narrower: **when a representation transition already
reveals which physical groups supply a destination, can it transport a valid
expiry proof without individually reading the incoming deadlines?**

## 2. A source group proves a property of every transferred subset

First use one fixed monotone deadline encoding `phi` and top value `M`, with
finite deadlines strictly below `M`. Let disjoint old supports be `E_i`, and
let each stored gate satisfy

\[
L_i\leq\min_{x\in E_i}\phi(d_x),\qquad \min\varnothing=M.
\]

A representation transition assigns every surviving old identity to exactly
one new group; it may also delete old identities and introduce fresh records.
Let `R_ij` be a conservative source-to-destination relation: every old identity
placed in new group `j` came from some `i` with `R_ij=1`. Extra edges are
permitted. Missing a real edge is not permitted. `N_j` is the fresh-arrival
multiset with exact available encoded deadlines. Define

\[
\boxed{L'_j=\min\!\left(
       \{L_i:R_{ij}=1\}\cup\{\phi(d_x):x\in N_j\}
       \right).}
\]

An empty union has value `M`. If the implementation keeps an old target gate
in a physically unchanged target, retaining it as one more minimum term is
sound, though it can be weaker than using known-empty information.

**Source-evidence transport theorem.** The displayed rule gives a sound gate
for every successor support without observing the deadline of any transferred
old record.

**Proof.** An old resident `x` in destination `j` has some source `i` included
in `R`. Thus `L'_j <= L_i <= phi(d_x)`. A fresh resident's own encoded deadline
is explicitly included in the minimum. These exhaust the successor support,
so `L'_j` bounds every successor resident. If there is no successor resident,
every encoded lower bound is sound, with `M` the strongest. ∎

This is a constructive specialization of F's sound-certificate framework,
not a new general semilattice theorem. The useful difference is concrete:
**individual incoming deadline reads are not information-theoretically
necessary when an already available source certificate can be transported.**
They may still be the cheapest way to retain enough precision.

Special cases follow without a resident traversal:

* **Split:** each nonempty child can inherit its parent's gate; a child known
  empty may take `M`. No min-deadline identity has to be decoded or routed.
* **Merge:** take the minimum of the source gates. Empty source gates may be
  ignored if emptiness is already known.
* **Local transfer:** lower the destination by the source gate; the departing
  source can retain its old gate. Known-empty source reset is exact.
* **Paid observation refinement:** if moving an owner already reveals its
  exact deadline, its exact encoding can replace that owner's coarser source
  evidence. This cannot justify reading the same native field for free.

The relation can be streamed from actual relocations. It need not be maintained
as a persistent matrix or new locator. A controller may pay one min fold per
moved record, or deduplicate known source/destination incidences with an already
bounded local plan. A deduplication array or sorting pass is a separate cost.
Membership of `R` alone does not identify the native records or prove that the
record mover preserves ownership.

## 3. Coordinate conversion is part of the proof

F uses saturating relative encodings. Write

\[
\phi_a(d)=\begin{cases}
M,&d=\infty,\\
\min(M-1,\max(0,d-a)),&d\text{ finite}.
\end{cases}
\]

For theoretical integer times, a source lower bound `l` can be converted to
a destination anchor `b` by

\[
c_{a\to b}(l)=\begin{cases}
0,&l=0,\\
M,&l=M,\\
\phi_b(a+l),&0<l<M.
\end{cases}
\]

**Conversion lemma.** `l <= phi_a(d)` implies `c_(a→b)(l) <= phi_b(d)`.

**Proof.** The zero case is the universal lower bound. If `l=M`, finite
deadlines cannot satisfy the premise, so `d=infinity`. Otherwise a finite
deadline satisfying the premise has `d>=a+l`, including when the source
encoding saturates; monotonicity of `phi_b` proves the claim. An infinite
deadline satisfies it as well. ∎

In the transport theorem use `c_(a_i→b_j)(L_i)` for each edge. Actual `Instant`
implementation must use checked anchor arithmetic and define a conservative
fallback if conversion cannot be represented; this file implements only the
finite integer model. A shared immutable anchor avoids conversion but is itself
a design choice. Saturation and clipping can lose precision.

Two minimal failures explain the special cases:

1. A source at anchor `0` has deadline `3`, gate `3`. A destination at anchor
   `2` encodes that deadline as `1`. Blindly copying `3` makes `now=4` encode
   to `2<3` and falsely skips a due record.
2. Source anchor `3`, deadline `0`, gate `0`: zero means only a universal lower
   bound. Converting it as the date `a+0=3` into anchor `0` produces `3`, which
   is unsound. The required converted lower bound is `0`.

## 4. The cost displaced into future observations

Source transport can be substantially less precise than exact-arrival repair.
Let `A={x:1,y:4}`, `B={z:4}`, with exact gates `1` and `4`. Move only `y` to
`B`, retaining `x` in `A`. Transport lowers `B` to `1`, though its exact new
minimum is `4`. At time `2` the destination performs a false scan. The minimum
identity did not move; its proof propagated because the proof covered all of A.

For repeated transformations using one anchor and no exact refresh or new
deadlines, make a time-expanded graph with an edge from old group `(t,i)` to
new group `(t+1,j)` for every included `R_ij`. Direct induction gives

\[
L_{t,j}=\min\{L_{0,i}:(0,i)\leadsto(t,j)\}.
\]

The graph tracks **certificate ancestry**, which can be wider than any actual
identity's trajectory. An empty ancestry gives `M`. Fresh exact terms or exact
refreshes add new source nodes; a refresh replaces its inherited proof. Thus a
small stale bound can spread to many groups through repeated redistribution,
even when the low-deadline record stays in place.

This also limits F's former false-scan accounting. Start with one group whose
exact minimum was `1`, delete that owner while retaining gate `1`, and split its
four remaining deadline-`4` records into four nonempty groups. At time `2`, all
four children fail the copied gate and find nothing due. One invalidating
deletion has created four false scans. An unqualified bound of one false scan
per deletion/extension is therefore false after unrestricted certificate
forking. The split/transport events or their proof copies need their own charge.
There is no contradiction with F's fixed-cell/refreshed-interval lemma.

No total-time or bounded-latency improvement follows just from eliminating the
deadline reads during movement. A useful experiment must measure both the
transition and the next cleanup observations. Compare exact-arrival folding,
source-gate transport, and exact full refresh on the same relocation trace,
including a stationary low deadline and repeated split/merge.

## 5. How this may reuse Q's observations

The minimal useful interface is a transition already exposing `(source group,
destination group, native owner identity)` or a proved partition mapping that
exposes the equivalent source cover. Its gate fold does not need a key-to-owner
lookup. The source and destination gate loads, address calculation, conversion,
fold, writes and later false scans are still charged.

For an ordinary lookup, a correct candidate filter supplies only the following:

* No candidates after complete routing/overflow exclusion proves key absence.
* A candidate still requires exact full-key equality, including full-hash
  collisions. A hash or fingerprint is not a native identity.
* A coherent gate `L` and captured observation time with `phi(now)<L` prove
  every resident in that gate's declared support is live at that time. The
  comparison does not identify the requested owner.
* If the gate fails, exact native deadlines remain authoritative. The failed
  gate does not imply that any resident is expired.

Avoid reading the clock on an already exact-negative path where the surrounding
API permits it. For a hit, the exact time and synchronization contract must be
fixed before comparing a per-record deadline against a group gate. Moving the
clock sample across acquisition can alter the API's observation time.

A mutation can expose empty support using the same occupancy observation it
already needs for placement. Resetting a known-empty group's gate to `M` is a
valid reuse of that observation. It is not valid to infer physical emptiness
from a key-specific negative query: another colliding or unrelated key may be
present, and expired records may still own allocations.

### The selected address-class representation

The selected sequential candidate allocates a native Node at a real aligned
address whose low slot-index bits encode a fixed future-route class. The
slab is aligned to `16*stride`, Node slots have power-of-two stride, and class
`c` occupies addresses with `(address/stride)&15 == c`. Reading a pointer which
the splitter already needs can therefore reveal the next four route bits,
while later capacity levels fall back to the cached full hash. This is an
allocation constraint on actual addresses, not arbitrary bits attached to a
pointer. The exact allocator and window theorem live in the main theory/code.

This representation supplies the destination side of a movement observation;
it supplies no deadline. A tile's gate belongs to its actual current support,
not to every object in the allocator slab. Source-gate transport can be applied
if the splitter captures each old tile's gate before clearing or reusing it,
then includes that gate at every actual destination. The theorem does not
permit skipping this capture because the Node has a convenient address class.
The allocator and tile have different partitions of native support.

The stable bits describe the key hash, not the allocation incarnation. For
example, allocate key `k` in slot `p` with class `c`, remove it, and reuse `p`
for a different key with the same class (even the same full hash). A delayed
raw handle sees the same pointer and class but a different owner. The current
exclusive `&mut self` mutation and borrowed `&self` lookup avoid this history
for safe live Rust borrows. Exported reusable coordinates would need their
own current-key/full-equality or old-incarnation contract; the class bits do
not supply a generation.

No pointer reconstructed from an address integer is needed. Keep the original
typed pointer with its allocation provenance and use its address only as
information. A slab's interior Node is not an independently allocated `Box`:
constructing a `Box::from_raw` for it would use the wrong deallocation contract.
Moving `(K,V)` out or dropping the Node in place, followed by eventual whole
slab deallocation with its original Layout, must be reviewed separately.
Under P-style retained roots, delaying whole-slab deallocation is insufficient:
the protected Node slot must not be overwritten for reuse while a permission
can still access its old incarnation.

The sixth-round dictionary need not adopt TTL to test its principal location
hypothesis. These equations define an optional later adapter contract and a
specific countercontrol, rather than a demand to add another subsystem now.

## 6. P compatibility: interpretation, protection and ownership stay distinct

Three closures must be distinguished:

| Obligation | What the observation must establish | Insufficient substitute |
| --- | --- | --- |
| Logical query interpretation | The route, candidate and terminal absence belong to one admitted version/cut | Same cache line or unchanged descriptor address |
| Native borrowing | Every dereferenced allocation remains alive from safe acquisition through its last use | A later validation failure or unexpired TTL |
| Unique destruction | Exactly one admitted token owns each removed allocation, and no permission still blocks it | A gate, a physical slot count or a route graph |

Q's fifth-round validated adaptive-cover lemma already handles a restricted
single-writer atomic-word setting. It requires every word governing an adaptive
path or terminal to be validated after all first samples, plus no repeated
complete word and separate native protection. A relocation must have a valid
decoder at every admitted installation prefix; double collection cannot repair
a coherent prefix which has actually lost an always-present key.

P's newer warning adds a distinct issue. An unchanged descriptor pointer may
resolve through a status word that changes old/new interpretation. Validating
only the pointer can accept a mixed old/new snapshot. The observation closure
includes that status or an equivalent protected resolved-root identity.
Native protection of the descriptor does not freeze its decision. Reusing Q's
query header to store a version can remove a separate address dependency only
if that header's entire access/phase/ABA contract is proved; spare bits alone
are not a publication algorithm.

The group relation `R` from section 2 cannot serve as P's death inventory. Two
physical occurrences of one pointer in different destinations have the same
group relation as two distinct allocation identities. Only the latter permits
two independent destruction tokens. Exact identity and multiplicity matter.
During a concurrent move, copy-before-redirect may intentionally duplicate
non-owning descriptors; it must not duplicate owning `Box` values.

Expiry also cannot grant reclamation. A reader may acquire a borrow before
deadline `d` and keep using it after `d`. Another thread's exact clock comparison
may remove its logical visibility, but freeing it before that borrow ends is
still invalid. Conversely, P's exact-death token can prove permanent future
absence under no-resurrection while a historical permission still blocks
destruction. A numeric gate cannot summarize that distinction.

Finally, P C4 assumes fresh roots inherit from their protected exact predecessor;
its latest disjoint note initially fixes native shard assignment. A capacity
change that migrates live native identities across ownership domains needs a
proved responsibility transfer, not just per-shard gate transport. The whole
expected-View API's same-base exclusion also cannot silently be replaced with a
local-key conflict check. The current sequential map avoids these concurrent
obligations through exclusive Rust borrowing; this is its explicit scope.

## 7. Executed finite check and limits

`transport_model.rs` independently enumerates old-group assignments, arbitrary
valid gates, every keep/move/delete choice and zero or one fresh arrival for
zero through three exact identities and three groups. The admitted finite
deadline alphabet is `{1,2,3}` with top `5`. It checks sound successor gates
and every admitted finite skip time. Cross-anchor conversion is checked
separately, including clipped finite times and infinity.

Executed with Rust **1.100.0**, Edition **2024**, `-D warnings -O`:

| Check | Cases |
| --- | ---: |
| Complete transport transformations | 22,366,800 |
| Successor-group checks | 67,100,400 |
| Admitted cross-anchor conversion inputs | 5,589 |
| Explicit failure witnesses | 5 |
| Violations of the asserted positive properties | 0 |

The five witnesses cover stale-proof propagation, split scan amplification,
omitting a real source edge, direct copying across anchors and interpreting
clipped zero as the source date. These counts are semantic checks, not measured
speed, a theorem over unbounded executions, a weak-memory proof or a test of
actual Rust raw-pointer reclamation. The source and result are bound in
`transport_receipt.json`. No benchmark was run for this compatibility note.

## 8. Primary antecedents and attribution

The elementary lattice transport is an application of established sound
approximation, not a claim of worldwide originality. Sources were opened and
checked during the sixth-round review:

1. Cousot and Cousot, POPL 1977, [Abstract interpretation](https://www.di.ens.fr/~cousot/COUSOTpapers/POPL77.shtml).
   Monotone sound abstract transitions precede this project; the proposed work
   concerns the exact physical observations and measured precision tradeoff.
2. Fan, Andersen and Kaminsky, NSDI 2013, [MemC3](https://www.cs.cmu.edu/~dga/papers/memc3-nsdi2013.pdf), section 3.2.
   Concurrent relocation false misses and version validation are established
   antecedents. Reusing tags or copying before removal is not itself new.
3. Linux primary documentation, [What is RCU?](https://www.kernel.org/doc/html/latest/RCU/whatisRCU.html).
   Removing reachability and waiting before reclamation are separate events.
4. WG21 [P2530R3, Hazard Pointers for C++26](https://www.open-std.org/jtc1/sc22/wg21/docs/papers/2023/p2530r3.pdf), section 2.
   Retirement already transfers reclamation responsibility and protected
   retired objects may require later attempts; P's removal of an extra OwnerMap
   is not a new general reclamation category.
5. Rust primary documentation, [pointer provenance](https://doc.rust-lang.org/std/ptr/index.html),
   [NonNull](https://doc.rust-lang.org/std/ptr/struct.NonNull.html) and
   [allocation Layout](https://doc.rust-lang.org/std/alloc/struct.Layout.html).
   Integer address observations do not substitute for valid provenance,
   alignment, bounds or live allocation. The opened online pages were 1.100.1;
   the prototype and finite verifier use the explicitly pinned 1.100.0 compiler.
6. Duck and Yap, [An Extended Low Fat Allocator API and Applications](https://www.comp.nus.edu.sg/~gregory/papers/lowfat2018.pdf),
   2018, sections 2 and 4.4. Real address organization conveying metadata and
   partitioning allocation regions by type are explicit antecedents. Thus the
   general idea of encoding information in genuine pointer locations is known;
   a fixed future hash-route class is a project-specific construction to assess.
7. Tang, Mai, Kuszmaul and Conway, [Succinct and Fast Tiny Pointer Hash Tables](https://www.vldb.org/pvldb/vol19/p2168-tang.pdf),
   PVLDB 19(9), 2026, sections 3, 4, 6 and 7. Their practical tiny pointers use
   a two-choice allocator and one-byte direction/slot code; dereference with a
   known ID uses arithmetic without a separate metadata load. The flattened
   form combines a 64-byte home block, SIMD filters and overflow tiny pointers,
   with reversible quotienting of fixed-width keys. This constrains claims
   about combining pointer arithmetic, allocation, filtering and compact home
   blocks. It is not a same-contract measured baseline for arbitrary native
   Rust keys/values in this experiment. Section 7.1 explicitly acknowledges
   finite counter wrap; its experimental counter choice cannot substitute for
   P's proof obligations under indefinitely delayed readers.

Frozen project sources: [F relocation gates](https://github.com/nazozero/nazo-state/blob/1913b57fa0e561acf9b83e95c1f75e26e9434886/research/round5-integrated/theory/RELOCATION_GATES.md),
[P partition](https://github.com/nazozero/nazo-state/blob/94f52885509d9a7ae08798ee3c8f7d790ca2bac7/research/native-lifetime/theory/OWNERSHIP_PARTITION.md),
[P disjoint frontier](https://github.com/nazozero/nazo-state/blob/94f52885509d9a7ae08798ee3c8f7d790ca2bac7/research/native-lifetime/theory/DISJOINT_COMMIT_FRONTIER.md),
and [Q adaptive cover](https://github.com/nazozero/nazo-state/blob/b2d44bb17dd83dab6396c24504306b1cb71eec11/research/identity-projection-round5/publication/COMPATIBILITY.md).
