# One fixed group cell and a mode-selected kernel shift

This is a parameterized mathematical construction for Issue #25. It extends
`PAIRED_CHORDS.md` from a fixed leaf pair to a fixed nonempty leaf group.
It is not a Rust implementation or a general multiwriter transaction result.

## 1. Fixed representation and prepared logical change

Let B be the incidence matrix of the fixed rooted tree, with hidden root h
and visible vertices Q. Fix a nonempty group G of distinct visible leaves.
Add one coded cell f with column

```
b_G = sum_(v in G) e_v + (|G| mod 2) e_h,
A   = [B | b_G].
```

All arithmetic is XOR of scalar words. The root term for odd group size
ensures the column has total XOR zero, so it lies in the image of B. The
new cell starts at zero and belongs to every member's query footprint from
initialization onward. Each member leaf's coded degree rises from one to
two. Other visible tree vertices retain degree at most three; the hidden
root can acquire additional incidence and remains outside the query API.

For prepared visible increments delta_v at members, define

```
r = sum_(v in G) delta_v e_v + (XOR_(v in G) delta_v) e_h.
```

This preserves total XOR and changes no other visible coordinate. The
target values and their native meaning must already be prepared; these
equations concern exact scalar values/handles, not cloning or XORing V.

Since tree columns are independent, there are unique tree vectors q0,p with

```
B q0 = r,       B p = b_G.
```

For a child-subtree edge e, explicitly

```
q0_e = XOR_(v in G intersect subtree(e)) delta_v,
p_e  = |G intersect subtree(e)| mod 2.
```

Thus p is binary and depends only on the fixed group, not the requested
values. It is nonzero because every member's own leaf edge has p_e=1.

## 2. The complete one-parameter family

For any scalar epsilon, put

```
q_epsilon = (q0 XOR epsilon*p, epsilon).
```

Then

```
A q_epsilon = B q0 XOR epsilon Bp XOR epsilon b_G = r.
```

Moreover, these are all physical increments with residual r in the graph
with this one extra group cell. A kernel element with last coefficient
epsilon must have tree part epsilon*p, by injectivity of B. Hence
`ker(A)={(epsilon*p,epsilon)}`: one free scalar-word parameter.

The classical incidence/kernel identity supplies representation freedom.
The relevant optimization question is which freedom leaves the cheapest
update whose final cell is observable by every changed visible point.

## 3. Atomic publication with the group cell last

For a nonzero request, choose epsilon nonzero. Prepare the tree vector
`q0 XOR epsilon*p`. Skip its zero coordinates, and install every nonzero
tree coordinate once at one fresh generation, unsealed. Install f with
increment epsilon and seal one last. Old committed deltas are folded into
each new base exactly as in the local-seal construction.

The visible residual support is contained in G, and every point in G
observes f. Therefore

```
supp(r) intersect Q subseteq supp(b_G).
```

The general local-seal support lemma applies. Before the final store, a
nonzero maximal-generation residual with no local seal must be interpreted
as pending. After commit, an unchanged visible point without the seal has
zero maximal residual, while every changed visible point observes the
sealed group cell. The last store atomically publishes the entire prepared
group change.

This remains valid after arbitrary admitted alternation with ordinary
single-point updates or other updates satisfying the same final-cell
support condition. A later overwrite of an incident old-generation cell
introduces a larger local maximum; otherwise the complete old increment
and its required final seal remain visible. A seal at a smaller generation
cannot certify the current maximum.

Fresh generations, fixed complete rows, SC whole-word accesses, one serial
writer, no cleanup/abort, and at most one write per cell per generation
remain premises. Double collection supplies a coherent row interval;
there is no separate phase lookup. This does not grant a snapshot to an
unvalidated or obsolete footprint.

## 4. Exact minimum within this fixed family

Define the static odd-cut set and the request-dependent fixed support

```
S = {e : p_e=1},
F = |{e : p_e=0 and q0_e != 0}|,
freq(epsilon) = |{e in S : q0_e=epsilon}|.
```

Outside S, the tree coefficient is q0_e and is unaffected by epsilon.
Inside S it becomes zero exactly when q0_e=epsilon. For epsilon nonzero,
the group cell itself contributes one nonzero coordinate. Therefore the
exact number of installed coded-cell words is

```
C(epsilon) = 1 + F + |S| - freq(epsilon).
```

It follows immediately that the optimal nonzero epsilon is a most frequent
**nonzero** q0 value on the odd cuts. The optimum is

```
1 + F + |S| - max_(epsilon != 0) freq(epsilon).
```

For a nonzero group request, some member has nonzero delta_v; its leaf edge
belongs to S and has q0_e=delta_v. Hence a nonzero observed value exists and
an optimum can be selected among those observed values. There is no need
to enumerate the entire scalar universe merely to find a candidate.
Ties are genuine equal-support choices; choose a documented deterministic
one if reproducibility is required.

This is an exact optimum only for the **fixed single-group-cell matrix,
nonzero final-group-cell grammar, and once-per-nonzero-cell installations**.
It is not an optimum over other encodings, other final cells, arbitrary
metadata updates or additional kernel parameters. A request that changes
only one member may instead use the earlier ordinary single-point path;
that alternative is not constrained to this family.

An all-zero request is handled before generation reservation as a zero-
store no-op. If artificially forced into the nonzero-epsilon family, it
would cost `1+|S|`; that is not the operation's global optimum.

For a nontrivial request, a single installed word occurs exactly when every
group delta equals the same nonzero epsilon. Indeed, no tree installation
means `q0=epsilon*p`, equivalently `r=epsilon*b_G`; the converse is immediate.
Thus the one-store case carries one common XOR parameter. An arbitrary
independent group assignment still communicates its other information in
the prepared tree corrections before the final commit.

## 5. Parameters, costs and scope

One group adds one atomic coded word, even when the group is large. It also
adds its fixed membership/address-discovery data. A reader needs a charged
way to find f from a member ID; at-most-three coded symbols does not make
that routing work free. All members share this word, so a store can affect
many readers' cache copies; no hardware advantage follows from the count.

The binary vector p or its odd-cut set S can be precomputed, with its
storage and construction counted. A direct q0 computation is a tree
postorder XOR; sparse path accumulation is another possible construction
with its own work/storage. Exact mode selection costs actual counting or
sorting work and temporary state. For example, sorting the observed
nonzero odd-cut values is a straightforward `O(|S| log |S|)` construction;
an assumed constant-time mode oracle is not part of the theorem. The cost
formula counts installation stores, not this preparation.

Several fixed **disjoint** leaf groups can each receive one group cell.
Every visible leaf then gains at most one symbol and the local phase
argument still applies under one common serial generation domain. But the
augmented matrix now has several kernel parameters. The single-parameter
mode optimum is not automatically a global optimum that may use all of
them together.

Fixed groups are not arbitrary dynamically chosen transaction footprints.
Runtime group creation changes discovery and needs a layout proof. Exact
native lifetime, FnOnce/panic behavior, multiwriter admission, durability
and performance remain separate stages. A small fixed group of toy values
may already fit a conventional packed atomic word; this construction does
not claim to invent that capability, parity, kernel algebra or the mode
statistic.

The result is a concrete M/C-stage connection: paid representation
redundancy creates a kernel parameter; that parameter changes the exact
cost of a locally discoverable atomic publication; in this family its
optimization reduces to a fully specified frequency calculation. No Rust
or broad experiment was written or run for this note. A separate small
checker should compare the formula with direct supports for every finite
epsilon, then verify split states against a direct visible vector.
