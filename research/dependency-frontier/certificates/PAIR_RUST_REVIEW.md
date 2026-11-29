# Independent review: index-free pair clock

Reviewed source: `pair_clock.rs`.
SHA-256: `b3b5538df1f530165cd294bf6365b39a72d5fca3868f89c351f8527f6432f633`.
Static review result: no must-fix correctness flaw found within the documented
sequential up-growing width-two / generated-certificate model.

## Algorithm correspondence

`Clock` retains only event principal stamps and two latest finalized levels.
The frozen boundary is their maximum. Input validation rejects unknown parent
IDs before any state mutation; the dependency pair is formed only by joining
accepted parents' principal stamps. This excludes the arbitrary-pair input
counterexample in THRESHOLDS.md.

The two latest comparisons are exactly raw threshold membership tests for the
known-color active maxima. Both false is the complete width-three rejection
condition. In the both-true branch, `n==frozen || d==[n,n]` is equivalent to the
proof's universal condition `max(d)==n`: without a live tail, both maxima cover
all events; with a live tail, the Shape invariant makes any pair crossing the
frozen boundary diagonal. The suffix-join branch's latest pair `(n,n+1)` matches
old-tail color zero / new-event color one.

The one-false branch maps `[false,true]` to touched zero, own one, and conversely
for `[true,false]`. It changes the touched latest level to n only when an actual
old tail exists. This condition is essential: when the tail is empty, n may be
the opposite color's last event. The code correctly preserves the old touched
maximum in that case. Setting the new event's own coordinate to n+1 produces
the exact principal ideal while keeping every parent coordinate bounded below.

No old stamp is rewritten; no tail interval is iterated or stored. The only
per-event persistent representation append is the two-word principal stamp.
The code's ordinary Vec growth retains the usual amortized allocation/copy
cost, which is separate from the logical one-record bound.

## Domain discipline and queries

`member_of` explicitly requires its receiver to be an event principal stamp
and its argument to be generated from accepted stamps/empty by max/min. Its
body is the proved two-coordinate dominance predicate. It is not a general
semantic-subset method on arbitrary certificates. `PartialEq` compares raw
words, not semantic ideals; the noncanonical-empty unit test preserves that
important distinction.

The tuple constructor and insertion mechanism are private in this prototype.
A future external API must keep generated certificates opaque or validate their
origin; accepting arbitrary numeric dependency pairs would invalidate both
membership and the width check. Input parent IDs supply complete actual edges,
not merely optional hints. Undeclared application conflicts are not detected.

## Staging and recovery scope

Semantic input errors occur before control or event history is mutated.
Allocation failure/panic handling between control updates and Vec append is not
a separately proved application-level staging protocol; this source is an
in-memory sequential research construction. Concurrent readers cannot safely
race a reallocating Vec merely because logical old stamps are immutable.

A complete accepted arrival prefix can reconstruct `latest` from its stamps:
diagonal stamps do not change it; a non-diagonal stamp's unique coordinate
matching its event level identifies its permanent color, and the other side
receives any intervening tail before that color's latest advances. This is
an inverse of the accepted transition, not crash recovery of arbitrary sparse
committed records. A stable event can be independent of an earlier unstored
arrival, leaving a chronological hole; the current dense-ID replay model does
not supply the metadata or rebasing needed to restart from that recovered
ideal. Actual effect bytes, complete durability evidence and publication
framing remain separate requirements.

## Independent supporting evidence

THRESHOLDS.md provides the parameterized proof and explicit domain
counterexamples. `check_thresholds.py` independently constructs explicit posets
through eight events, retains ghost/generated certificate closure under max
and min, checks every ideal, and validates immutability and complete width
rejection. Root's source-linked Rust oracle run remains separate evidence.
