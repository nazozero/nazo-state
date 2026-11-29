# Dynamic-native source and validation contract

This continuation follows completed R3 evidence
`3fd25503cb614ec2ed64e7c20859d7594a2da523`. It adds a separate crate and
different workload. No old scalar test or benchmark is replayed.

The proof in `theory/DYNAMIC-MEMBERSHIP.md` and its independent review extend
the fixed-grid invariant to arbitrary current keys and exact local membership
changes, with fixed row/column label domains. This is a joint local change
of observation and action membership, not a free global change of basis.

The source uses full `u64` key equality, boxed non-Clone native payloads,
arbitrary exact numeric metadata values, point assignments, insert/remove,
same-/cross-column relabel and current-column-dependent row feedback.
Metadata is explicitly 64 GF(2) lanes. Native payloads remain ordinary owned
values; the scalar algebra is not applied to arbitrary V.

Correctness gates run only this new crate:

```sh
python3 research/issue24-round5/scripts/run_dynamic_checks.py
```

The four new tests compare mixed histories with an independent literal key
map, verify empty-membership/base cancellation, test two-key parity without
identity loss, and verify non-Clone payload addresses and exact destruction.
The mixed histories use five shapes, 2,048 operations each. Every operation's
response is compared; full map/column checks occur periodically and finally.
These are finite tests, not exhaustive dynamic-state proofs.

All commands use Rust 1.100.0 / Edition 2024, offline dependency-free builds,
formatting, all-target Clippy with warnings denied and release compilation.
The 90-second bound is per command. Code, compiler, actual binary and complete
command outcomes are retained in `evidence/dynamic-checks.json`. The driver
refuses to replace an existing receipt. Source is published before execution.

## Next new hardware discriminator, not yet timed at this source freeze

Compare ordinary eager row tags with actual per-row odd-column index against
factored current per-column exceptions. Both pay identical exact-key hashing,
Box ownership, BTree updates, insertion/deletion and relabel operations. The
eager peer already avoids raw payload scans; it is a transparent semantic
control, not a claim about the best possible mature engine implementation.

Use fully dense metadata and initial exception degrees 0, 1, 8 and the full
row count. Include insertion/removal/reclassification churn as well as a pure
point control. A square even-sized grid with degree one has full-rank
interaction despite a one-entry exception in each column. Full degree makes
the interaction zero at initialization while the chosen factored evaluator
still scans all exceptions: a deliberately retained adverse representation.

The generated trace bounds the live churn pool and relabel anchors; the
current support is therefore controlled by a stated workload, not by an
unproved universal theorem. Its initial/maximum/final exceptions and actual
mutation counts are recorded outside timing. Feedback, key operations,
exception lookup/maintenance and removal destruction are inside timing.

Freeze the runner and finite matrix before measuring. Use separate latency
and throughput passes, source/binary checks, all matching digests and exact
final keys/labels/values/payload identities. Do not infer full allocation bytes
from entry sizes or omit BTree-node overhead in a purported memory total.
No full-engine, concurrent, TTL, durable or adversarial-hashing guarantee is
claimed by this numeric-metadata witness.
