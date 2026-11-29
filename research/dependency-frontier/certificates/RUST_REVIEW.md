# Independent review of the Rust dependency prototype

Reviewed source: `frontier.rs`, SHA-256 `c6a6a245d50fcc46a0539791a82779d32622925541aa372ae62cf2cd1247d15f`.
Reviewer scope: static correctness review; root owns compilation and independent
set-oracle execution. This review did not execute physical persistence or
concurrent readers/writers. Source revisions after this digest need their own
review of changed paths.

## Result

No must-fix correctness flaw found under the documented sequential, up-growing,
width-two model with complete explicit input dependency handles. This is not a
production-readiness decision. Missing application conflict edges, late edges
between old events, native payload lifetimes, allocator panic staging, physical
storage sync, and concurrent publication are outside this source's contract.

## Dependency preservation

`predecessors_contain` checks the union of immutable principal ideals of the
provided parents. It includes each parent itself because each principal ideal
includes its own event. It tolerates redundant ancestors and duplicate parent
handles semantically, although repeated queries are charged. The input defines
all graph edges; it cannot detect an undeclared application dependency.

Each old principal ideal remains an ideal after an up-growing extension: no new
event can precede an old one. Thus the new-event predicate (`event == new_id`
or membership in a parent ideal) is downward closed on the new current poset.
The two cuts computed by `last_prefix` therefore denote exactly its intersection
with the two current chains. Querying a parent's old root never consults a new
stream slot, avoiding the inherited stale-slot counterexample.

## Transition completeness and rejection

The two chain maxima of a connected nontrivial incomparability component are
incomparable. If neither is a predecessor, they plus the new event witness
width three. If one is a predecessor, its entire chain and all sealed earlier
components are predecessors; any incomparable events in the other side remain
a chain. If both maxima are predecessors, incomparability can occur only in a
suffix of the singleton tail. With no active component, the old graph is a
chain and the same suffix property holds.

These observations justify the two top tests and tail binary search, and show
that width-three rejection is complete under the existing invariant. Invalid
parent IDs and both-maxima rejection occur before arena or live-state mutation.
The code has no later fallible semantic rejection branch. Allocation failures
or arithmetic exhaustion are not a supplied panic-recovery protocol.

## Immutable expression operations and searches

`Run` has half-open bounds. `Concat` preserves increasing disjoint handle sets
and records correct extrema, length, and height. Membership chooses one child
by the right child's least handle; a gap routes to the left child and is then
rejected by its bounds. No false event is filled in by an enclosing range.

`last_prefix` tests actual first/last members of each expression and the actual
first member of its right child. Its numeric midpoint search happens only
inside a contiguous Run. Therefore it does not call the monotone predicate on
missing handles between disjoint subexpressions. Given a true ideal predicate,
its endpoint tests and branch decision find the exact final included member.

`combine` rebases onto the current roots by actual membership of both old
certificates. Union and intersection of ideals are ideals. Consequently the
prefix search is valid even when the old certificates use different historical
partitions. Taking componentwise maxima/minima of mismatched cut coordinates
would be incorrect; this implementation does not do that.

## Structural bound

The suffix-touch transition allocates at most two prefix concatenations, one
prefix-tail run, one prefix-tail concatenation, and two active runs: six nodes.
The snapshot adds at most two prefix/active concatenations; tail is empty.
This gives eight. Active-component touch uses at most four nodes plus two
snapshot joins. A universal arrival's snapshot uses at most four nodes.
All old nodes remain immutable. The bound excludes Vec capacity relocation,
certificate arrays, verification clones, and allocator work, as documented.

## Outstanding dynamic evidence and useful targeted controls

The root's independent oracle should compare all old ideals and snapshots,
true transitive closure, current two-chain legality, union/intersection, and
mutation-free rejection. In addition to maximal-parent enumerations, two useful
small controls are redundant/duplicate parent lists and a width-three insertion
after a nonempty prefix has already been sealed. These exercise the declared
input API and the absence of free earlier-prefix assumptions.

No result here removes the O(n) possible expression depth or retained history.
Stored `events` and `snapshots` are explicit growing arrays. The durable-cut
proof in THEORY.md requires persisting actual event effects and immutable nodes;
this Rust source currently supplies neither native effects nor a filesystem
record layer. An in-memory certificate becoming valid is not a durability event.
