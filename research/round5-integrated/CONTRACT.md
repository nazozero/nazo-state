# Contract before implementation

## Logical state and observations

A resident is an exact key, one owned native value and optional exclusive
monotonic deadline. Read returns a borrowed live value only while the affected
region is protected. Removal/replacement returns ownership only after prior
borrowers finish. Non-Clone values are supported. Key Hash/Eq and destructors
must not panic or re-enter the same store; callbacks may panic before publication
with no staged store changes. Interior-mutability writes are outside rollback.

Each transaction declares distinct keys, acquires its regions in a global order,
samples one observation time, calls its closure exactly once, stages changes, and
publishes all changes before releasing the first region. TTL renewal affects only
a currently live incarnation and does not move or serialize its native payload.
Cleanup reclaims expired residents but is not needed for exact read visibility.

Native allocation is explicit: the experimental cell moves Box descriptors,
never surviving native pointees. The baseline does not promise permanent native
addresses, so compare both ordinary values and an explicitly boxed baseline.

## Candidate

Four-owner region. For occupancy at least two, order of its first two exact
identities encodes the route-continuation bit; at least one of them has the
region's minimum deadline (None means positive infinity). Empty/singleton
encodings follow the inherited #34 occupancy grammar. Full keys distinguish hash
collisions. Cyclic routes terminate after one full region cycle.

Do not assume a small local certificate eliminates full lookup, overflow-counter
maintenance, growth, lock acquisition, payload allocation or expiry-repair scans.
Every one of these remains in the complete path and in the contribution ledger.

## Hypotheses and controls

H1: shared witness pair is closed under insert/delete/renew/route-bit changes with
bounded local descriptor motion; independently enumerate finite cases and derive
parameterized proofs. Payload bytes and destructor identity must be preserved.

H2: its expiry-summary saving can outweigh pair reordering and two dependent
deadline loads. Controls: exact same routing/native semantics with an independent
cached minimum, a scan-min variant, and baseline Store. Include no-TTL, sparse
expiry, dense expiry, early/late renewals, misses, hash collisions and growth.

H3: a guarded exact-key coordinate can be reused without writer invalidation when
it is treated as an untrusted positive candidate. This is a separate optimization
and must not be credited as originality of the joint pair. Stale negative results
are never cached without a separate absence certificate.

H4: durable payload/lifecycle factorization reduces bytes for TTL-only changes;
recovery keeps payload origins through complete lifecycle replay before expiry
filtering. The framing and sync barrier are inherited controls. Stable evidence
precedes publication and failed I/O retires the durable handle.

The lazy-recovery equivalence claim is for complete logs produced by the accepted
stable codec/schema and for the restored logical state. This observation contract
excludes externally observed codec side effects and promises about the number or
order of obsolete payload deserializations. Lazy decoding does not preserve
rejection of arbitrary historical schema-invalid payloads with valid outer
checksums. Complete frame, checksum and operation-metadata validation remain
mandatory; serializer/deserializer call counts are reported as work, not hidden
as equivalent user effects.

## Measurement

Rust 1.100.0, Edition 2024. Freeze source/binary hashes before timing; correctness
and actual critical-loop inspection precede accepted results. Separate throughput,
service latency and resource observations; report P95/P99/P99.9 as measured with
their sample counts/arrival policy. Bind CPU affinity but do not equate it with
physical exclusivity. Do not infer PMU counts from wall-clock time or assembly.

Kevy Embedded and Valkey are compared only for matched byte/scalar operations,
not native ownership, native callbacks or unimplemented transaction contracts.
Volatile and durable tiers remain separate. No aggregate full-engine winner is
declared from a restricted tier. Retain reversals and unsuccessful candidates.

## C3 key-domain extension

C1/C2 required Ord for a collision tie-break. C3 inherits Q R2
`eebc84266b024631b0f0bb3d098c53e8f38a846f`: simultaneously live, stable Box
addresses provide a strict record order. Complete hash and Key equality remain
the authority. Key now requires Eq+Hash only. Pointer addresses are compared
as integers, never reconstructed into pointers, persisted or used as restart
identity. Region guards retain the native lifetime premise.
