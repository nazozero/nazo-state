# Four slots and three residues: finite separation by a known matching construction

Tracker: https://github.com/nazozero/nazo-state/issues/8

This note records human-readable arguments independently reviewed by a separate agent and checked by finite state enumeration. It makes no literature novelty claim. The positive construction uses established two-choice placement/matching ideas. Its universe contains exactly six keys, not an arbitrary set of integer residues. The general zero-state/one-relocation frontier remains open. See `RESULTS.md` for executed evidence and its limits.

Use the strict model in `README.md`: one unchanged `(residue, opaque payload)` record per exact key; canonical empties; no persistent origin metadata; fixed slots; exact read-only queries; no interpretation of opaque payload data. Counts and control decisions can be derived by scanning the four slots and need not be retained between operations.

## Zero moves cannot guarantee full capacity

Assume four slots, three residues and no movement or rewriting of existing records. Insert three distinct exact keys using only two residues, for example `(0,0)`, `(1,0)` and `(0,1)`. A claimed full-capacity dictionary must support this state. It has one empty slot, and neither home of residue 2 is present.

Now branch from this identical state. One continuation inserts `(0,2)`, the other inserts `(1,2)`. Give the new key the same opaque payload value in both continuations. No existing record can move or change, and there is exactly one available slot. The final physical layouts, including payload bytes, are identical, but the required dictionaries differ. Exact read-only queries cannot distinguish them. The assumption is impossible.

More generally, this full-capacity obstruction applies whenever `2*(U-1) >= m-1`: choose `m-1` old keys avoiding a residue whose two homes are both absent. For even `m=2g`, `U>=g+1` suffices. This result is about full capacity and does not replace the earlier large-universe half-capacity bound.

The case `m=4,U=2` has no such obstruction: dedicating one slot to each of its four exact keys supports full capacity with zero movements.

## A finite one-move construction

Label the four slots by the vertices `0,1,2,3` of `K4`. Map each exact key to an edge:

| Residue | Home 0 edge | Home 1 edge |
|---|---|---|
| 0 | `{0,1}` | `{2,3}` |
| 1 | `{0,2}` | `{1,3}` |
| 2 | `{0,3}` | `{1,2}` |

The two edges for a residue are disjoint and together cover all vertices. Store its record at either endpoint of its exact-key edge. Therefore `(residue, physical slot)` recovers home without a stored origin bit. A query examines the two endpoints of its requested edge and compares exact residues. Its opposite-home counterpart has disjoint allowed endpoints, so successful and unsuccessful queries remain exact even when both homes of a residue coexist with unequal values.

The table describes fixed algorithm parameters for this finite alphabet. It is not a mutable routing table or a stored origin certificate.

### State invariant

Every record occupies an endpoint of its edge; no two records share a slot. In addition, when exactly three live edges form a three-leaf star, the star center is empty and the three records occupy the leaves.

All other endpoint-injective layouts with at most four edges are allowed. The three-edge graph types are precisely a triangle plus an isolated vertex, a four-vertex path, and a three-leaf star.

### Insertions with fewer than three existing records

With zero or one record, the new edge always has a free endpoint.

With two records, if adding the new edge makes a star, keep the star center empty. If the center was already empty, place the new edge at its previously unused leaf. Otherwise move the center's existing record to that edge's empty leaf, and place the new record at its own unused leaf. This uses one existing-record relocation at most.

If the resulting three-edge graph is not a star, use any free endpoint of the new edge. If both endpoints are occupied, inspect their two assigned records. Both cannot have their alternative endpoint equal to the other occupied vertex: that would require the two existing exact keys to be the same edge. At least one blocking record has a free alternative endpoint. Move it there and place the new record in its old position. This uses one relocation and leaves an allowed three-edge state.

### Insertion into a three-record state

For a triangle, the empty slot is the isolated vertex. Every absent edge touches it, so insertion needs no relocation.

For a star, the center is empty by invariant. An absent edge joins two leaves. Move either leaf's star-edge record into the center, then put the new record at that leaf. This uses one relocation.

For a path, the unique empty vertex is a root. The endpoint-injective assignment of the three tree edges points every occupied vertex's assigned edge toward this root. If the new edge touches the root, insert directly. Otherwise it joins occupied vertices. At least one endpoint is a neighbor of the root: when the root is internal, only one occupied vertex is not its neighbor; when the root is a leaf, the two non-neighbor occupied vertices already have a path edge between them, so their connecting edge cannot be the new absent edge. Move the selected neighbor's assigned edge into the root, freeing an endpoint for the new edge. Again one relocation suffices.

A full region has no further state restriction. Inserting a fifth distinct key is outside the capacity guarantee.

### Deletions

From at most three records, simply erase the requested record. A resulting state with at most two records has no extra invariant.

From four records, erase the requested record unless the remaining three edges form a star. A resulting triangle or path already satisfies the state invariant.

If deletion leaves a star with center `c`, the four-edge graph before deletion was that star plus a chord between two leaves `a,b`. The other leaf is incident to only its star edge, so in the full layout it must store that edge. The remaining triangle on `a,b,c` occupies its three vertices in a cycle. The deleted chord `ab` was stored at `a` or `b`. If at `a`, the center necessarily stores edge `ca`; if at `b`, the center stores `cb`. Move that center record into the newly empty corresponding leaf. The center becomes empty, restoring the star invariant with one relocation.

Every move transfers the entire unchanged record along its own edge. Its home and opaque payload association therefore remain unchanged. There is no reinterpretation of two same-residue payloads.

### Consequence and verification scope

These cases give a complete sequential strategy with no origin state and at most one existing-record relocation per insertion or deletion, supporting all subsets of at most four keys from this six-key universe. Combined with the unique-hole obstruction, it yields a finite zero-versus-one-movement separation. The mathematical argument passed independent agent review; execution verified the complete selected-state closure.

`k4_witness.py` independently enumerates endpoint-injective layouts and applies only the three-edge-star invariant. It does not synthesize an arbitrary decoder and does not use the MILP successor generator. It then calls the independent exact keyset/position checker to verify closure under **every** legal user request. Execution confirmed the predicted selected-state counts by live count `1,12,48,60,30`, totaling 151; all 57 logical key subsets and 846 state/request pairs are covered, each with at least one allowed successor. This does not enumerate every possible physical successor. It is exact finite checking, not a proof-assistant formalization or a practical large-universe algorithm.

Prepare a source checkpoint before running:

```sh
python3 research/data-layout/theory/k4_witness.py \
  --output research/data-layout/work/origin-k4-construction.json

python3 research/data-layout/theory/origin_solver.py \
  --check-witness research/data-layout/work/origin-k4-construction.json
```

This construction is separate from MILP feasibility. Agreement provides cross-checking; disagreement requires fixing the proof, generator, or model before reporting a positive result.

## Why this does not solve the unrestricted question

The fixed lookup rule decodes home from each record's residue and absolute slot independently of the other records. Such a local decoder cannot guarantee full `m`-slot capacity when there are at least `m` distinct residues, even with unrestricted movement.

To see this, fix any physical slot `v`. For each residue, the allowed slot sets for its two homes must be disjoint for exact local decoding. At least one home's allowed set therefore excludes `v`. Choose `m` distinct residues and, for each, a home excluding `v`. All `m` records would have to occupy only the other `m-1` slots. This is impossible. Empty allowed sets would only make the capacity claim fail sooner.

The K4 construction has three residues and four slots, so it does not violate this restriction. Extending it to arbitrary residues by reusing the three edge partitions would not preserve full-capacity guarantees. A larger-universe `b=0,d=1` construction would need a context-dependent decoder, a different representation, or a relaxed requirement. This local-decoder obstruction does not rule out arbitrary permutation-based contextual decoding.
