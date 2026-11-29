# Fifth-round integrated state research

Research issue: [#37](https://github.com/nazozero/nazo-state/issues/37).
Production baseline: `306d40af3cbf2fa591ddc7735064078ce2000903`.
Independent branch: `research/round5-integrated-state`. No main merge.

This work tests a concrete shared-witness representation: the first two exact
native owners in a small region simultaneously encode its continuation bit and
contain a minimum-deadline owner. The purpose is to eliminate an independently
maintained expiry summary, while charging its repair, dependent loads and native
ownership costs. Pair-order bits, hash routing, locks and WAL framing are credited
existing techniques. A new-to-project combined invariant is not proof of global
originality or a full-engine advantage.

The prototype provides arbitrary exact Eq+Hash keys, native non-Clone
values, callback-scoped borrowing, owned removal, TTL-only renewal, declared-key
atomic transactions and optional synchronous persistence. Region locks are the
explicit publication/lifetime witness; Local Seal is not layered inside them and
credited a second time. The new local representation is measured separately from
its inherited synchronization and routing machinery.

C1–C3 produced complete paths and narrower local improvements, but no internal
full-engine performance win. All 927 retained C1–C4 timing rows remain available.
C4 therefore changes an exact minimum obligation to a safe observation gate,
while keeping exact native state. Its four matched eager/lazy and inline/side
controls separate repair scheduling from physical scan density. The implemented
source passes all 57 debug and release tests. C4 completed 294 native throughput,
84 separate native tail, and 144 external byte comparison runs.
See `FEEDBACK.md` for all reversals and `RESUME.md` for the exact next action.
C4 side gates improve sparse expiration markedly in this guest, while ordinary
scalar and byte operations do not establish a general win over Baseline/Kevy.
The next isolated experiment studies guarded movable owner arenas, preserving
the baseline callback contract while charging their relocation and vacancy cost.

`theory/CERTIFICATE_REPAIR.md` derives the common-command intersection criterion
linking compatible representation families, exact future cache repair and
conservative expiry certificates. It includes information limits and explicit
non-compositions; existence never substitutes for a paid implementation.
`theory/OBSERVATION_GATES.md` supplies the C4 strict-skip proof, monotone time
encoding and a restricted false-scan charging theorem with clipping excluded.

## Evidence and recovery

- `SOURCE_SNAPSHOT.json`: fixed inherited sources and research boundaries.
- `CONTRACT.md`: semantics, candidate/controls and measurable hypotheses.
- `representation-review.md`, `visibility-review.md`: independent derivations.
- `hardware/`: actual host admission, source-bound runner and compact receipts.
- `prototype/`: Rust 1.100.0 / Edition 2024 implementation and meaningful tests.
- `RESUME.md`: latest effective checkpoint and exact next action.

All timing in the current guest is exploratory until #35's physical-resource and
PMU admission is actually satisfied. Unavailable counters stay null with errors.
