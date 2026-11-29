# Local visibility from a final-edge marker

This construction is restricted to one hidden root and single-visible-position
replacements. It excludes visible-visible swaps, general batches, settlement,
abort, changing topology and generation reuse. Those operations cannot be added
to this interface merely because another prototype supports them.

The starting point is the exact root-to-target path increment from
`OBSERVABLE_BOUNDARY.md`. The new fact is that its visible phase can be inferred
from the local word pattern itself. No global counter, remote anchor read or
stored anchor address is needed.

## 1. Atomic representation and writer transitions

Each edge word contains

```
(base, delta, generation, seal)
```

where `seal` is one bit. Initial words have generation 0, delta 0 and seal 0.
There is one writer, with a fresh increasing generation for each nontrivial
replacement. Completed terms can remain installed until a later operation
folds them into its base. There is no cleanup pass.

For a prepared visible replacement `x_v -> y`, compute
`delta=x_v XOR y`. If it is zero, do not modify any word or consume a generation.
Otherwise the increment is delta on the root-to-v path and zero elsewhere.
Prepare all required information before exposing the first write. Replace each
non-final path word atomically with

```
(old.base XOR old.delta, delta, new_generation, 0).
```

Replace the target-adjacent edge last with the same fields except `seal=1`.
That final data store is the logical commit. A later operation begins only
after this store. Old terms are safe to fold because they have committed.

For the fixed arithmetic tree, the final edge is `v-1`. Walking from
`parent(v)` upward to root 0 writes all other edges; then write `v-1`. This
requires constant route state, no endpoint preflight and no path Vec. The
phase theorem below uses only a simple uniform-delta path and a final seal;
it does not rely on a particular order of the other edges.

## 2. A local phase lemma

Take a coherent incident-edge snapshot at a **visible** vertex u. Define

```
P = XOR over incident words of (base XOR delta)
G = maximum incident generation
R = XOR of delta over incident words with generation G
F = OR of seal over incident words with generation G.
```

Every observed generation below G has committed: a word from G could only
have been installed after the serial writer finished the preceding operations.
An old seal from a smaller generation does not establish the phase of G and
must not participate in F.

**Local phase lemma.** If `R != 0` and `F=0`, generation G is pending.

Proof. Generation 0 has only zero deltas, so the premise implies `G>0`.
Suppose instead that G had committed. Every edge of its root-to-target path
was installed once with the same nonzero delta. No such incident G edge could
have been overwritten subsequently: any later write would carry a generation
larger than G and contradict the chosen local maximum. Therefore all path
edges incident to u are still present at generation G.

Since G occurs locally, u lies on that path. If u is its visible target,
the incident path edge is the final sealed edge, contradicting F=0. If u is
an internal visible vertex, exactly two incident edges carry the same delta,
so their XOR is zero, contradicting `R!=0`. The remaining endpoint is the
hidden root, excluded from the lemma. This exhausts the cases.

Conversely, F=1 directly certifies that G's final edge has been installed;
therefore G has committed. If R=0, its contribution to this query cancels and
its phase is irrelevant. These observations prove the exact decoder

```
visible_value(u) = affine_offset(u) XOR P XOR (R if F=0 else 0).
```

The affine offset is zero at visible positions in the balancing-root layout.
This formula is valid at every coherent intermediate state, including a
stalled writer, multiple old committed generations, a target next to the root,
and the initial generation-zero state. It does not inspect any nonincident
word or infer that arbitrary incoherent collections are snapshots.

### General fixed linear representation

The same argument gives a broader mathematical tool. Let `x=a+A c` be a fixed
binary linear representation of XOR-word cells, with fixed observed rows Q.
For a prepared cell increment q, write each cell in `H=supp(q)` once under a
fresh generation and choose a final sealed cell `f in H`. Put

```
R_Q = supp(Aq) intersect Q
N(f) = {observed rows v : A_(v,f)=1}.
```

If every admitted update satisfies **`R_Q subseteq N(f)`**, the same pure
local decoder is correct for every observed row, using its complete fixed A-row
support. A row with empty support directly returns its fixed affine value;
no maximum of an empty collection is required.
Indeed, if a local maximum generation has committed, none of its incident
cells can have been overwritten without creating a larger local maximum.
Its complete local residual is therefore `(Aq)_v`. If that residual is nonzero,
v belongs to `R_Q` and must observe f's seal. Thus a nonzero maximum residual
without a seal implies pending; smaller observed generations are committed
by serial order, exactly as in the tree proof.

Within this specific decoder grammar, the coverage condition is also necessary:
immediately after committing an update, a changed observed row outside N(f)
has nonzero residual and no local seal, so the proposed decoder would retain
its old value. This is not an impossibility result for other representations
or publication protocols.

The root-to-visible-target tree replacement is the case where `R_Q={target}`
and f is incident to that target. General A may have different query support
and increment-construction costs; the three-incidence bound does not transfer
automatically. This parameterized statement has no additional general-matrix
implementation or experiment in the current checkpoint.

## 3. Concurrent point reads and arbitrary allowed pauses

Collect the incident packed words, compute their local summary, and collect
them again. Accept only if every word matches; otherwise retry. Each edge is
written at most once per modifying generation and later writes have strictly
larger generations. Without wrap, equal packed words cannot conceal an
intervening write.

For an accepted attempt, all collected incident words are simultaneously
stable after the last first-collection load and before the first validation
load. The local decoder is a pure function of that common snapshot and is
correct by the lemma. Any point in that interval is a linearization point.
The reader may pause across any number of later replacements allowed by the
remaining generation budget; changed words cause a retry.

No per-reader announcement, phase descriptor, global scan or status lookup is
used. This is an SC atomic-word proof. It does not prove a weaker memory-order
implementation or absence of hardware synchronization instructions.

## 4. The marker supplies necessary information in this observation model

Use the fixed arithmetic tree at n=5, initially all zero, and query vertex 1,
whose incident edges are 0=(0,1) and 3=(1,4).

- History A requests visible replacement `v4 -> 1` and installs only its
  non-final edge 0: `(base=0,delta=1,generation=1,seal=0)`. Edge 3 is still
  initial. The queried vertex 1 has logical value 0.
- History B requests visible replacement `v1 -> 1`. Its sole path edge 0
  becomes `(0,1,1,seal=1)` and the operation commits. Edge 3 is still initial.
  The queried vertex 1 now has logical value 1.

After deleting the marker, the full local `(base,delta,generation)` views are
identical but require different answers. A deterministic exact decoder with
only those observations cannot distinguish them. This proves a need for some
distinguishing information in that observation model; it is not a universal
lower bound requiring a separate bit in every possible representation.

## 5. Scope controls

**Hidden-root read fails even without concurrency.** At n=5, replace v4 by 1
from an all-zero initial state. After commit, edge 0 has delta 1, generation 1,
seal 0; the seal is at edge 3, outside the root footprint. The local formula
returns 0 at root 0 although its balancing value is 1. The hidden coordinate
is not a native handle and is not part of the supported read interface.

**A visible-visible swap breaks the lemma.** On the three-vertex star, start
with labels `[3,1,2]` and swap leaves 1 and 2 using delta 3, sealing only the
edge next to leaf 2. After commit, leaf 1 has one generation-1 unsealed edge
and nonzero residual. The local formula treats it as pending and returns 1
instead of 2. A completed operation now has a changed visible endpoint that
does not contain the seal. This is exactly the case ruled out by the theorem.

**One unvalidated collection can be torn.** A reader of vertex 1 can load
old edge 0, then let a replacement at v4 complete, then load new sealed edge
3. Its mixed collection produces a false value although vertex 1 never
changed. The final marker removes phase lookup; it does not remove the need
to justify a coherent incident collection.

Settlement, abort and tag reuse remain outside the current interface. This
does not prove that every such extension is impossible; it requires new
transition rules and a new proof. In particular, the existing swap/cleanup
API must not silently call this specialized decoder.

## 6. Packing and complete costs

One sufficient W-bit layout satisfies

```
2w + q + 1 <= W.
```

For 16-bit base and delta in a 64-bit atomic word, 31 bits remain for generation
and one for the marker. This permits at most `2^31-1` modifying generations
before exhaustion, without wrap. It extends a finite horizon; it does not
permit infinite reuse during arbitrary reader pauses. Unlike the former
anchor representation, no edge address occupies the packed word.

With N visible positions plus the hidden root, there are N packed edge words.
A nontrivial replacement at depth L uses exactly L shared data stores,
including its committing seal, and no settlement or separate commit store.
Private generation/route state, initial construction, validated operand
preparation and native storage remain charged separately.

The uniform point reader uses `2*degree(u)` incident-word loads per successful
attempt, at most six on the fixed degree-three tree. It uses no other phase
loads, including while a writer is pending. Retries and owner/slot addressing
in a multi-plane application are additional work. No hardware speedup is
inferred from those operation counts.

These six loads are an upper bound, not a lower bound. A visible degree-one
vertex depends on a single atomic word and no outside phase. Its first load
already forms a coherent snapshot, so a separately justified leaf reader can
return after one load. The current uniform reader still validates; the leaf
specialization is a later optimization, not an executed result of this proof.

## 7. Fixed-owner planes and visible-vector reads

Under the ownership-aligned initialization in `COLORED_PLANES.md`, a visible
point can use this decoder on its owner plane only. Other planes contribute
zero at that point, even when their physical tree paths overlap. Every plane
has its own generation space; local maximum and seal reduction are never
performed across unrelated planes.

For a set of visible points, collect all their owner-plane incident words,
then validate the entire collected footprint. An accepted common interval
gives one coherent snapshot for every pure local decoder, hence a simultaneous
visible-vector result. Charge the gathered words and any deduplication; this
does not create an atomic cross-owner write transaction.

## 8. Finite independent evidence

`checker/local_seal.py` checks root-hidden visible replacements over tree sizes
3–9, target values 0–3 and every request prefix through depth two. It compares
every coherent transition with a direct visible array, and retains the marker,
hidden-root and swap scope controls above. Its SC component independently
interleaves reader loads with successive writer repairs and submits resulting
visible histories to the direct-array linearizability oracle. Removing
validation or publishing the seal first are distinct negative mutations.

Finite checks do not replace the parameterized proof, and the mathematical
packing above does not by itself establish a safe Rust implementation.
