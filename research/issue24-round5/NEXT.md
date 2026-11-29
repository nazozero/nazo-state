# Continuing after the round-five native reference reversal

Recover from the newest published `RESUME.md` and Issue #24 checkpoint.
Never rerun a completed old gate or measurement just to recover context.
All code uses Rust 1.100.0 / Edition 2024. No production merge or integration
is implied; these remain independently reviewed research artifacts.

## Immediate new question: a fixed transform with local incidence edits

The native degree64 result has H initially zero but E=H−J dense. It is a
counterexample to this reference, not an information lower bound. A new
candidate stores actual incidence in a fixed bounded-degree rooted-tree
derivative: d[h,v]=H[h,v]−H[h,parent(v)], with zero above the root. Its dual
controller image is z[v]=sum of p over the subtree rooted at v. Telescoping
gives H_h p=sum_v d[h,v]z[v]. A single key-incidence edit changes the node
and its children; a tag edit updates ancestors. A balanced binary tree bounds
those supports by three and logarithmic depth respectively. Query cost is
the number of nonzero current derivative coefficients, not matrix density.

Before execution, prove and independently review the exact rule, implement
one separate `boundary/` native-key crate, and freeze its finite gate plan.
The unchanged `dynamic/` crate may provide the public operation/trace contract
and semantic peers through a path dependency. No old binary/evidence may be
overwritten. After successful gates, freeze a new bounded measurement plan
with dense constant, fixed-tree-aligned, contiguous and irregular cases.
Keep every adverse result and count actual changing derivative support.

The fixed tree is public descriptor information. It cannot be optimized for
an unseen matrix for free. Changing the tree or row-label order may require
discovering and rewriting many coefficients, even if the old matrix had few
boundaries. Arbitrary irregular matrices may have linear boundary support.
This is a distinct fixed algebraic coordinate choice, not a container switch.

## Proof-only continuations

1. Multi-period actions and observations: derive gcd-fold interaction images
   from exact cyclic intersection counts. Separate correction-space rank from
   feedback rank, including coefficient cancellation in finite characteristic.
   Charge redundant tags used to retain local supports; minimum-dimensional
   bases may make physical work denser. Do not claim arbitrary convolution.
2. Adaptive action completion: search for small reusable certificates of the
   reviewed affine-leaf predicate. The exact minimax recurrence can be
   exponentially expensive. A practical policy must charge all computation,
   control/cache access and planning rather than treating the recurrence as
   a constant-time oracle.
3. Basis/reference changes: distinguish a supplied valid descriptor from
   discovering one in raw data, and explicit coefficient conversion from
   implicit algebraic transport. Existing rank-one reference counterexamples
   forbid claiming free global rematerialization.

## Transfer obligations kept open

The current native proof permits arbitrary exact keys in fixed label domains,
numeric metadata and non-Clone payloads with sequential semantics. It does
not provide dynamic label-domain growth, concurrent atomic publication,
durable commit or arbitrary TTL extension. The monotone TTL witness and its
revival counterexample remain separate. Preserve these scientific results
without forcing a production integration when a required semantic bridge
has not been proved and measured.
