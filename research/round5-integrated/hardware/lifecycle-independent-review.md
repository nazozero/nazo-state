# Independent review: lifecycle replay kernel

Reviewer role: hardware/reference-engine track, independent of the lifecycle
module's author. Reviewed file: `prototype/src/lifecycle.rs`, SHA-256
`a7ce03cfbcb8f5f5a9e488743f518fbe4fce860d3978cb2d41b3ff2ced7d373b`.
This hash includes the author's wording correction from “authenticated” to
“validated”; no implementation change was requested by this review.

## Result

No correctness defect was found under the module's declared admitted-log,
stable Hash/Eq, nonpanicking destructor and allocator assumptions. This is an
approval of the narrowly stated replay kernel and its proof obligations, not
of arbitrary journal bytes, publication, fsync, schema migration, or main merge.

The independent focused verifier is `hardware/lifecycle_verify.rs`. Two fixtures
use a constant hasher, distinct exact keys and non-Clone payload drop counters.
They verify a mixed frame with an early Delete/Put followed by a wrong-origin
Renew is rejected without changing resident state; the subsequent valid frame
can reuse the rejected transaction ID; duplicate exact keys are rejected;
every accepted/rejected payload is dropped exactly once; renewal preserves its
original origin; and an expired newest replacement never reveals an older
immortal payload. A maximum-ID frame is accepted and wrap to zero rejected.
The verifier executed successfully with Rust 1.100.0 / Edition 2024, warnings
denied. It is a focused independent check, not exhaustive enumeration.

Reproduction from the repository root:

```sh
rustc +1.100.0 --edition 2024 -D warnings \
  research/round5-integrated/hardware/lifecycle_verify.rs \
  -o /tmp/nazo-lifecycle-independent
/tmp/nazo-lifecycle-independent
```

## Proof audit

Define the reference state after an accepted frame prefix as a partial map from
logical key to the last unremoved Put's payload, that Put's transaction ID, and
the deadline assigned by the latest subsequent accepted Renew for that origin
(or the Put deadline if no such Renew exists). The reference has no intermediate
restart-time expiry filtering.

The empty map and `last_tx=0` establish the base case. Before any map mutation,
`apply_frame` rejects a nonincreasing ID, duplicate logical key, renewal without
a resident, or renewal naming a different origin. Validation borrows the entire
incoming vector; the temporary key set is dropped before its entries move.
Hash collisions are resolved by Eq and do not equate distinct keys.

For an accepted frame, every key occurs at most once. Therefore none of its
validated renewal predicates can be invalidated by an earlier operation in the
same frame. Put installs exactly the new reference triple. Delete removes exactly
that key. Renew updates only the deadline of its already validated resident,
retaining the payload and origin. Capacity is reserved before effects; the
application loop has no fallible codec or I/O branch. Under the explicitly
excluded panic/OOM cases, it cannot return a partial semantic rejection.
Only after all effects does `last_tx` advance. This establishes the induction.

The final predicate is exactly `deadline is None or now < deadline`, so it uses
exclusive expiry and removes the latest resident without searching older
history. A successful historical renewal is replayed against its exact origin,
not re-evaluated at restart time. This is why an originally expiring payload
remains available until all lifecycle transitions have been processed.

The Rust ownership audit is straightforward: operations own incoming K/P values;
the map owns resident K/P values; `resident` returns a borrow tied to `&self`;
mutation requires `&mut self`; and `into_live` consumes the map. No raw pointer,
unsafe block, native clone, stored alias or generation reuse is introduced.

## Boundaries that remain necessary

- The caller must provide the intended complete validated frame sequence. Strict
  increasing IDs are not, by themselves, proof that no historical frame is missing.
  Gaps are accepted intentionally; origin checks detect invalid Renew references,
  not arbitrary missing independent keys or log segments.
- The caller decides that each renewal was valid when originally executed. This
  module does not contain the original clock observation and cannot independently
  certify that historical condition.
- All frames/metadata must still be validated even if a payload becomes obsolete.
  Skipping native payload decoding is equivalent only in the admitted valid codec
  domain. It must not be presented as equivalent rejection behavior for arbitrary
  corrupt historical payloads or a changed schema.
- “Frame unchanged on Err” refers to replay state. The consumed rejected operation
  vector is dropped; caller-visible destructor effects are not rolled back.
  Hash/Eq/Drop panics and process OOM are explicitly outside the promised contract.
- `P` may be bytes or a stable offset, but the type parameter does not implement
  mapped-file lifetime, offset validation, log compaction, zero-copy I/O or a
  bounded-retention policy automatically. The actual durable integration currently
  retains encoded byte vectors and charges their allocations/copies.
- Checksum validation is not cryptographic authentication. The author's wording
  correction removes that ambiguity. No hostile log-writer protection is proved.

The finite tests support the implementation review; the induction establishes
the unbounded prefix property within these explicit premises. Neither proves
that a filesystem sync occurred before external visibility. That remains an
independent durable-publication obligation.
