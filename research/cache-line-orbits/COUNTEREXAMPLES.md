# Preserved failures and scope corrections

## F1: a full cycle of positive continuation counts

Found by independent same-team review after the C2 source freeze. The C2
`hash_slot` and `get_hashed` loops stopped only on a zero crossing count.
A table can have slack yet every crossing count can be positive.

Minimal two-cell witness (capacity four descriptors per cell, resize threshold six):
1. Insert five keys whose home is cell 0: four stay there, one goes to cell 1.
2. Delete three keys resident in cell 0.
3. Insert four distinct keys with home cell 1: three fill it, one crosses to cell 0.

There are six records, four in cell 1 and two in cell 0, and P0=P1=1.
A missing key has no zero certificate and C2 would loop forever.

Correction: both exact-hash discovery and public reads inspect at most one full
cycle and return absent on reaching their start again. Insertion still has a
free-cell guarantee from the load bound. Regression tests cover all three
generic representations and both exact-word representations. Original C2
source is preserved in Git, with the first timings marked historical only.
The corrected source is rerun, including the same performance matrix.

This illustrates why exact local certificates do not automatically supply a
global terminating search: a nonzero count means some route continues, not
that this query has an unbounded valid continuation.

## F2: unnecessary recovery of a hash bit

When full Key is already stored in an owning record, exact equality decides the
query. If routing depends only on q=hash>>1, storing/recovering the omitted hash
bit is unnecessary. ResidueMap discards that bit, retains exact keys, and
embeds the same continuation flag without any permutation decode or movement.
A comparison only against full-64-bit ExplicitMap would omit this stronger
control. See theory/ORBIT_HARDWARE.md for the representation-level proof.

The next exact-u64-key candidate instead stores q=key>>1 in the cell and only
V in the Box. Here q cannot distinguish keys 2q and 2q+1; the home bit carries
real logical identity. This is a genuine restricted key tier, not a claim that
the original generic-key failure has disappeared.

## F3: metric transport does not solve weighted finding

See theory/METRIC_MOVES.md for the unequal-value-size line/ultrametric
counterexamples and the q=3 fixed-K nearest-anchor finder obstruction.
Neither refutes all geometric indexing or all implicit representations.
