# A zero append does not preserve a cached decoder footprint forever

Issue #25. This is a finite mathematical interface check for a proposed
append extension of `LOCAL_SEAL.md`. The current Rust seal type has a fixed
boxed edge array and a fixed visible capacity; it does not expose append.
The counterexample below is therefore not a claim of a callable append bug
in that source. It rejects a future adaptation that shares existing mutable
edge cells across layouts while letting new queries use an obsolete layout.

## 1. Exact model and notation

Use encoded vertex IDs in this note. Root 0 is hidden; visible Rust index i
would refer to encoded vertex i+1. Let `e_(v-1)` denote the edge from
`parent(v)` to v in the fixed arithmetic tree. With four encoded vertices,
the visible vertices are 1, 2 and 3, all directly adjacent to root 0.
Appending vertex 4 creates a new child of vertex 1.

The old and new footprints of the same visible vertex 1 are

```
F_old(1) = {e0}
F_new(1) = {e0,e3},    e3 = (1,4).
```

An edge word is `(base,delta,generation,seal)`. The local seal decoder uses
the maximum generation over the selected footprint, folds all smaller
generations, and includes the maximum coefficient if a seal at that same
maximum is present. In the notation of `LOCAL_SEAL.md`, it returns
`P XOR (R if F=0 else 0)`.

Existing edge cells remain shared across the two layouts. Generations are
fresh and never wrap; there is one writer. No memory deallocation, weak
memory, ABA, or writer overlap is needed for this counterexample.

## 2. The complete layout-generation counterexample

Start with visible values

```
x1=1, x2=2, x3=3.
```

Their XOR is zero, so a total-XOR-zero hidden root is initially zero. The
initial edge words are `e0=(1,0,0,0)`, `e1=(2,0,0,0)` and `e2=(3,0,0,0)`.

Append encoded vertex 4 at value zero, with new edge `e3=(0,0,0,0)`. This
addition alone changes no existing decoded value, because the new term in
vertex 1's incidence row is zero.

Next replace visible vertex 4 by 4, using generation 1. The root-to-4 path
has edges e0 and e3. Its delta is four. The non-final store and committing
target store produce

```
e0 = (1,4,1,0)
e3 = (0,4,1,1).
```

Under the new footprint, vertex 1 still decodes to 1: the two maximum
generation deltas cancel. Even the old footprint happens to return 1 at
this particular checkpoint: its sole unsealed delta is treated as pending.
That accidental agreement is not a proof of future compatibility.

Finally replace visible vertex 1 by 5. Its current value under the new
layout is 1, so the new delta is `1 XOR 5 = 4`. The sole root-to-1 path edge
e0 folds its previous committed value `1 XOR 4 = 5` into the new base and
is the final sealed edge:

```
e0 = (5,4,2,1)
e3 = (0,4,1,1).
```

The new-layout result is

```
(5 XOR 4) XOR (0 XOR 4) = 1 XOR 4 = 5.
```

Generation 2 is the local maximum and is sealed. The generation-1 term is
already committed, so this is precisely the new decoder's answer.

But a reader using `F_old(1)={e0}` obtains

```
5 XOR 4 = 1,
```

since its observed generation 2 is also sealed. The omitted e3 contributes
the missing four.

| Checkpoint | e0 | e3 | Correct visible x1 | Old-footprint result |
|---|---|---|---:|---:|
| Initial four-vertex layout | `(1,0,0,0)` | Absent | 1 | 1 |
| Zero append | `(1,0,0,0)` | `(0,0,0,0)` | 1 | 1 |
| Replace v4 by 4, committed | `(1,4,1,0)` | `(0,4,1,1)` | 1 | 1 |
| Replace v1 by 5, committed | `(5,4,2,1)` | `(0,4,1,1)` | 5 | **1** |

### A new call using a retained old layout fails linearizability

Let the reader retain the old layout, but invoke its query of vertex 1
**after both replacements have returned**. Leave the writer paused for the
entire query. The reader's first and validation loads of e0 are equal, so
ordinary edge-word validation succeeds. Nevertheless it returns 1 while
the logical value is 5 throughout its invocation interval.

There is no possible linearization point for this call. Allowing an old
layout to survive in memory does not authorize it to answer new calls
against the current state. An explicitly historical snapshot API would
be a different contract and would also need a matching historical data
version; retaining topology alone does not preserve one.

## 3. Which proof premise was lost?

The double-collection proof establishes that every **selected** edge word
coexisted in one interval. It does not prove that the selected set is the
current complete incidence row. The local phase lemma assumes that every
edge of a completed generation incident to the queried vertex is included.
An obsolete footprint can omit such an edge even though none of the
included words changed during the read.

The new edge's initial zero makes two layouts observationally equivalent
only at the initialization checkpoint. Their future update actions are
different: later repairs can change that edge and can fold its effects
into an existing edge's new base. Therefore zero-extension equality is not
closed under subsequent operations using the new decoder.

This is a concrete future-congruence failure. It does not invalidate the
fixed-layout seal theorem, and it does not show that all append schemes
must pay the same metadata or synchronization cost.

## 4. A simple correct finite alternative: fix the complete footprint

Choose a maximum capacity C in advance, construct the complete fixed tree
for C visible rows plus the hidden root, and initialize every inactive row
to zero. Every query always uses its footprint in this **full capacity
tree**, including currently zero child edges. The declared visible/admitted
row domain can be a separate exact predicate.

Then admitting a preexisting zero row is a membership change, not a decoder
change. Existing readers already include e3 in the example, so later writes
cannot hide its contribution from their footprint. The original fixed-tree
seal proof remains applicable to all admitted replacement operations.

This construction charges C edge words from the beginning, even when far
fewer rows are admitted. Existing queries may read zero cells that a smaller
tree would not contain. A current admission decision, exact key lookup and
publication of that decision remain explicit work. It is a fixed-capacity
positive model, not physical dynamic tree growth or free arbitrary-key
insertion. The current scalar source already has a fixed-capacity
representation, but does not implement this additional admission API.

## 5. A second finite alternative: validate a fresh layout identity

Here the decoder really changes after a zero append. The following is a
deliberately charged correctness baseline, not an implemented new API or a
claim of minimal metadata access.

### Complete assumptions

1. One writer serializes zero-append structural operations and scalar
   replacements. Every replacement uses the current complete layout.
2. Each layout has an immutable identity and incidence rule. Its identity
   is never reused. In an append-only arithmetic prefix tree, the strictly
   increasing vertex count itself can serve as that identity; no separate
   revision field is mathematically necessary for this restricted model.
3. A zero append initializes the new cell(s) to zero and makes their
   addresses safely available before publishing the new layout identity.
   It does **not** change any old cell. Subsequent replacements begin only
   after the new identity is published.
4. All cells used by admitted readers remain at stable addresses. A finite
   preallocated edge pool supplies one explicit realization. If actual
   allocations/layout objects are introduced, retain them through the
   admitted reader horizon or provide a separately proved lifetime
   protocol; an unprotected loaded pointer is not a lifetime proof.
5. A reader obtains the **current** identity at the start of every new
   operation. A cached identity is at most a hint and cannot bypass this
   observation. All shared reads and publications in this baseline are SC.

### Read algorithm

```
l0 := load current layout identity
derive the complete row F(l0,v)
collect those edge words
compute the fixed-layout local seal result
validate those same whole edge words
l1 := load current layout identity
accept only if edge validation succeeded and l0=l1
otherwise retry from a fresh current identity
```

For an accepted read, non-repeating layout identity implies no layout
publication occurred between the two layout observations. The complete
edge-collection interval lies inside this constant-layout interval.
Before a zero append is published, its preparation changes only new zero
cells and therefore does not change the old decoded rows. After
publication, all replacements obey the new fixed incidence rule. The
ordinary common-interval edge proof thus applies to the accepted layout,
giving a legal linearization point for the query.

If a new row is absent according to a freshly loaded layout, a pure
absence result may linearize at that observation under an append-only
admission contract. It is not permission to use stale layout identity for
a later call.

In the example, a retained old layout cannot pass the initial current
identity observation on a new call. A reader that began before the append
detects the changed identity on its final validation and retries. It need
not decode an unchecked union of old and new footprints: that is a
different possible transition algorithm requiring its own invariant.

### Charged costs and limitations

- A successful existing-row attempt pays two current-layout word loads in
  addition to its edge collection/validation; retries are charged too.
- Every append publishes an additional layout/admission identity and must
  safely initialize/address the new cells first.
- The finite preallocated-pool realization pays for its capacity upfront.
  A retained immutable-layout realization pays for every unreclaimed
  layout and cell, including address-discovery structures and reader
  ownership. Retention is not made free by a copied layout number.
- Tag freshness, layout freshness and native object lifetime are distinct
  obligations. The edge generation's no-wrap condition does not by itself
  validate the layout identity or protect its allocation.
- This proves only zero append with no old-cell rewrite before layout
  publication. Subtree migration, reparenting, deletion, recycled row IDs,
  nonzero insertion as one external operation, and concurrent structural
  writers are not covered.

The original metadata-first/edge-first publication counterexamples have not
been erased. This baseline uses a particularly simple preparation that is
already a semantic no-op on the old layout. If an extension modifies old
cells before publishing layout metadata, it must prove every such state
interpretable; merely adding a final version comparison is not that proof.

## 6. Next finite research step

Retain the exact four-to-five-vertex history above as a required negative
control. A proposed dynamic interface should state whether it fixes the
full physical footprint or changes a current layout, then enumerate the
new-cell initialization, identity publication, later replacements and a
reader paused before **and** newly invoked after the change.

A positive finite state machine must show a joint layout/data observation
interval and count address discovery and lifetime state. Investigate
whether a local layout witness can replace the conservative two global
identity observations, but do not import the fixed-row seal theorem as if
it had already supplied that witness. No new engine or broad experiment
is implemented by this note.

## Evidence level

The negative history is completely evaluated above with explicit words and
queries; the positive constructions are parameterized proofs under listed
assumptions. No Rust append API, allocation-lifetime protocol, concurrent
migration checker or hardware measurement was run. The fixed source is
`LOCAL_SEAL.md`/`seal.rs`; the relevant interfaces are
`DYNAMIC_INTERFACE.md`, `OBSERVABLE_BOUNDARY.md` and
`LIFETIME_INFORMATION.md` in this same research directory.
