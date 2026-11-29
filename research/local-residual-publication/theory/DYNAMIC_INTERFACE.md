# Dynamic occupancy, native lifetime and durable publication: exact interfaces

These are subsequent mathematical interfaces for Issue 25. They do not imply
that the scalar prototype is a dynamically growing native state engine.

## 1. Remove the fixed visible XOR restriction with one balanced coordinate

The fixed-tree encoder requires a constant XOR over **all encoded vertices**.
This need not restrict the visible application coordinates if one additional
vertex is reserved as a balancing coordinate. Given visible scalar handles
`x_1,...,x_n`, encode

`x_* = S XOR x_1 XOR ... XOR x_n`.

The full `(n+1)`-vertex vector has fixed XOR `S`. To change any prepared visible
coordinates by residual vector `r`, change the hidden coordinate by
`r_* = XOR_i r_i`. The augmented residual has XOR zero, hence a unique tree-edge
increment. The anchor theorem can publish that whole increment atomically.

For one visible replacement `x_v -> y`, let `delta=x_v XOR y`; toggle the unique
path from v to the balancing vertex by delta. The visible vertex becomes y,
the balancing coordinate changes by delta, and every other visible label is
unchanged. `OBSERVABLE_BOUNDARY.md` strengthens this: because only the visible
endpoint needs a local witness, choose its adjacent edge as the final anchor
and omit settlement entirely. `anchor.rs` now implements this fixed-root
replacement and its independent finite receipts are retained in `results/`.
This is algebraic homogenization with a charged extra coordinate, not a newly
claimed algebraic law or an implemented arbitrary-key insertion.

The balancing label is not a native handle and is never dereferenced. A fixed
capacity slot model may reserve visible handle zero for absence. Installing
or removing an immutable handle then becomes a visible replacement using the
same path construction. The extra vertex changes storage from `n-1` edge words
for n fixed-sum visible positions to n edge words for n unrestricted visible
positions. The construction must not claim the original one-symbol saving.

This gives a concrete route from permutations to fixed-capacity occupancy.
It does **not** choose a row for an arbitrary key, prove absence without exact
key comparison, resize the tree, or preserve declared-key isolation when
different logical updates share physical paths. Finding slots and admitting
writers remain separately charged problems. No dynamic-topology result is
claimed from a fixed additional coordinate.

## 2. Growing or replacing the decoder is a different operation

If topology changes from B to B', preserving unchanged visible labels requires
`a+B c = a'+B'c'`, not merely a short old-tree path. In characteristic two,
the difference contains `(B'+B)c'` in addition to `B(c'+c)` and the affine
change. This matrix expression first requires a common row/edge coordinate
embedding; for a growing topology explicitly pad absent coordinates with their
specified values before adding the operators. A reader must also obtain one
coherent row-addressing rule.

A future finite experiment should replace one leaf or one local degree-three
subtree, write the operator difference explicitly, and make both row discovery
and its residual part of the visible state. It should retain a reader paused
across the addressing change. No live researcher or existing broad migration
benchmark is needed for that small test.

## 3. What the native borrow control actually establishes

The Rust test keeps immutable non-Copy `Value` objects in a fixed boxed arena,
encodes their exact scalar indices, retains a reference to one value across a
swap, and verifies the same address is found at its new logical row. No value
bytes are cloned or XORed. The original borrow remains valid because the
entire arena outlives it; borrowed identity does not depend on a logical row
remaining assigned to that value.

That executed control is in the counter-based `lib.rs` Boundary/Settled model;
it is not a separately executed anchor-native-lifetime experiment.

This is a zero-copy locator-to-borrow positive control for a retained immutable
arena. Its memory cost includes every arena object for the full arena lifetime.
It establishes neither mutable aliases nor safe reclamation after remove,
TTL, reinsertion, capacity reuse or an arbitrary long-lived external borrow.
Cancellation of a query's publication coefficient says nothing about when an
already borrowed native object may be destroyed.

Next native test: use fixed-capacity occupancy, exact stable handle generations,
and a deliberately paused borrowed value while its logical row is removed and
reassigned. First model which object remains alive and charge retained bytes;
do not select a reclamation mechanism merely to declare the scalar result
production-ready.

## 4. Panic and WAL boundary

The research `Repair` guard completes an unfinished operation when dropped;
forgetting it prevents a later operation from reusing the pending generation.
Completing on drop is not the final engine's required abort-before-publication
panic staging. In particular, setting a pending delta to zero before commit
would create a false local settled witness in the current decoder.

A correct later abort representation must distinguish an aborted zero from a
committed zero, or prove a different local interpretation. One extra flag is
a possible research parameter with a real atomic-width cost, not an accepted
solution. Prepared owned values and FnOnce evaluation must finish at the
appropriate staging boundary before the published locator can expose them.

For sync-before-publication durability, the final anchor store must follow a
proved stable-log event covering the complete prepared increment and its
dependencies. Merely moving the volatile commit into a data edge supplies no
such event. A bounded crash-state experiment should enumerate crashes before
and after log stability, anchor installation and settlement, and independently
decode recovery. No WAL or durability prototype is included in this checkpoint.
