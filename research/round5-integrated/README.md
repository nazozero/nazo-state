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

The prototype provides arbitrary exact ordered/hashable keys, native non-Clone
values, callback-scoped borrowing, owned removal, TTL-only renewal, declared-key
atomic transactions and optional synchronous persistence. Region locks are the
explicit publication/lifetime witness; Local Seal is not layered inside them and
credited a second time. The new local representation is measured separately from
its inherited synchronization and routing machinery.

C1 produced a correct full path but no internal full-engine performance win. C2
therefore repairs only invalidated minimum evidence and strengthens the cached
control in the same way. See `FEEDBACK.md` for the negative result and the next
physical discriminator.

## Evidence and recovery

- `SOURCE_SNAPSHOT.json`: fixed inherited sources and research boundaries.
- `CONTRACT.md`: semantics, candidate/controls and measurable hypotheses.
- `representation-review.md`, `visibility-review.md`: independent derivations.
- `hardware/`: actual host admission, source-bound runner and compact receipts.
- `prototype/`: Rust 1.100.0 / Edition 2024 implementation and meaningful tests.
- `RESUME.md`: latest effective checkpoint and exact next action.

All timing in the current guest is exploratory until #35's physical-resource and
PMU admission is actually satisfied. Unavailable counters stay null with errors.
