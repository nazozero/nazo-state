# Initial candidate freeze

Frozen before prototype implementation, 2026-11-29 (Asia/Shanghai).
These are hypotheses, not originality claims. They were derived without reading
the candidate results of other parallel nazo-state research tracks.

Let a version be `v = (key, payload, incarnation, born, retired, deadline, group)`.
Let an observation carry a logical snapshot `s`, a monotonic instant `t` and the
group-generation view `G`. A simplified visibility predicate is

`born <= s < retired AND t < deadline AND v.group_generation == G[v.group]`.

This expression defines semantics, not an implementation. Safe reclamation also
requires that no permitted reader or recovery process can still need the version.
An absent deadline or retirement is represented mathematically by infinity.

## A. One total spatial/temporal order

Hypothesis: map arbitrary keys and lifetimes into a single ordered location so
point lookup and due-state enumeration follow the same order without auxiliary
information or movement on renewal.

Reject if arbitrary independent key/deadline permutations require a second
relation, scanning unrelated records or moving a renewed record. Construct the
four-record crossing-order example and a renewal that reverses deadline order.
Do not generalize a comparison-model argument to every word-RAM algorithm.

## B. Spatial cells with conservative validity certificates

Hypothesis: keep owned records at their key-derived location, summarize the
earliest possible invalidation in each small cell, and search summaries instead
of maintaining one expiration item for every update. Extending a deadline may
leave a conservative early certificate unchanged. Cleanup repairs a certificate
after examining the actual cell. A hierarchy may find sparse due cells quickly.

Invariant: `certificate(cell) <= every current finite deadline in cell`.
Exact reads still check the record, so a stale-early certificate costs work but
cannot expose expired state or skip an actually due cell. A decreased deadline
must lower the certificate before the mutation is observable.

Reject the universal claim if concentrated hashes, many cells containing one
expired record, or repeated renewal of the current minimum force near-full
scans. Measure tree-maintenance writes, inspected entries and cleanup latency,
not only average throughput. Compare against both flat cell certificates and
an indexed heap that does not accumulate stale renewal nodes.

Prior art review must include augmented search trees, priority search trees,
blocked timer structures and conservative summaries. Structural familiarity
precludes calling this arrangement an original algorithm on its own.

## C. Shared lifetime domains

Hypothesis: objects that really share a lease, invalidation group or publication
boundary use one lifetime record. Renew/invalidate the domain without touching
all its members; keep independent per-object limits as necessary.

Reject for arbitrary independent TTLs: changing a shared deadline must not renew
unrelated members. Old incarnations must not become live after a group is
reused. Every saved per-member update may introduce a per-read lookup, retained
metadata, synchronization or recovery obligation. A group invalidation counter
is known technology; only a proved new representation would justify novelty.

## D. One event relation and several views

Hypothesis: represent insertion, renewal, invalidation, retirement and durable
commit as changes in one relation and derive visible state and reclamation from
frontiers over those events.

Reject the claim of one physical subsystem if arbitrary-key reads still need a
materialized index, frequent renewal retains unbounded events, or progress
frontiers require uncounted coordination. A log can encode all changes without
making all efficient queries share one index. Compare with temporal databases,
differential dataflow, MVCC and recovery logs before asserting novelty.

## Candidate selection rule

Start with counterexamples A/C/D and a minimal implementation of B, plus a
restricted shared-lifetime experiment if the model supports it. Preserve
negative findings. Only expand into concurrent or durable implementation after
a component advantage survives equal-semantics tests and independent review.
