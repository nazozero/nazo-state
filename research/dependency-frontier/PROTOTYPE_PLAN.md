# Frozen prototype hypothesis and acceptance

Before compiling/running: 2026-11-29, Issue #29.

## Construction

Represent the two current chains by immutable `Run(lo, hi)` and
`Concat(left, right)` nodes, with monotone exact arrival identities. Keep a
permanently sealed prefix, the last nontrivial incomparability component, and
a trailing interval of singleton components. The transition is proved in
`math/RESULTS.md`; the persistent sequence mechanism is credited in
`sources/PRIOR_ART.md`.

The API receives a borrowed slice of older event handles specifying the
actual immediate dependencies. It does **not** receive a free reachability
oracle. Each old event has an immutable two-root/two-cut certificate for its
own principal ideal. A dependency question about a new event is answered by
querying those parent certificates, lazily stopping on the first witness.
The externally supplied edges define the model; discovering application
conflicts or undeclared edges remains outside this prototype.

After inserting x, create its principal-ideal certificate by monotone prefix
search over the new roots with predicate `e == x || e <= some parent`.
Certificates can also represent unions/intersections of old certified ideals
through the same charged search. Componentwise max on mismatched roots is
never used. All old roots and event handles remain valid.

## Claims to discriminate

- At most eight new representation nodes per accepted insertion; zero old
  expression-node rewrites, exactly two logical stream slots. Logical
  event reassignment is measured separately and can be unbounded.
- Each direct dependency is resolved through historical certificate queries.
  Discovery uses at most two active-chain-top tests and logarithmically many
  tail tests; certificate construction has additional charged searches.
- Every current root partitions exactly all arrived identities into chains;
  every retained old certificate returns its original exact ideal.
- Width-three insertions and invalid parent handles are rejected before
  changing representation state.

The unbalanced DAG can have linear depth. The number of structural writes is
not total update complexity. Logical node creation does not count allocator
growth copies. Retaining all certificates keeps linear shared history.
No native payload, concurrent weak-memory or physical filesystem claim.

## Acceptance and budget

Use exact Rust 1.100.0, Edition 2024, safe standard-library code. Independent
Python enumerates naturally labelled width-two posets and maximal-parent
sets without using the Rust implementation. Check complete relation,
two-chain legality, all earlier principal ideals, all snapshots, union/meet
and counts against explicit sets. Include the fixed four-event negative
control and long-tail/linear-depth families. Initially <=60 s per run; store
compact exact counts and source hashes, no timing comparison or binaries.
