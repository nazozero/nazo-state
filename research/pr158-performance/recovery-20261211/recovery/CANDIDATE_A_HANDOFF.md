# Replication effect candidate A handoff

This is a newly reconstructed candidate, not restoration of the lost previous candidate. No compilation, test execution, benchmark, or remote ref mutation was performed for this handoff. Source comparison and peer review are complete; runtime acceptance remains pending. The inherited source manifest must be regenerated before a source freeze gate.

## Git objects

- Recovered core base: `d99565f4b2d8b5b09371f5dc658427fe01b2c6f0`.
- Identical-oracle parent: `894e3323a48e0c839bbeba32cec0e5fccf7b4c0d`; tree `904985df3976d7c3403169392cd187953ced07a4`.
- Candidate: `3f370a2079952c1811be8b6d55cfa33599183041`; tree `33cc34c445f6a71194994d92efae449d960a806a`.
- Tests blob, identical in both compared trees: `bfb9c84718e6854d1f902680332c1630c1161200`.

The oracle commit adds `effects_tests.rs` and its four-line test module declaration only. The candidate production commit changes only `effects.rs` (45 additions, 20 removals).

## Worktrees and patches

- Parent: `/workspace/scratch/9b095fa4a08b/candidate-effects-parent`.
- Candidate: `/workspace/scratch/9b095fa4a08b/candidate-effects-option`.
- `candidate-a-parent-oracle.patch`: base to identical-oracle parent; SHA256 `8edef77a7fcc24fe6295af84e19befbf098d6f195d29177d03db41ce322d0149`.
- `candidate-a-source.patch`: parent to candidate; SHA256 `d4c0b3dde5a143e3fe8df0c0962e3f6d4bf9c1d708b508e0b443c448523018f6`.

Both worktrees were clean at handoff. The parent is directly runnable; no patch application or production-source replacement is needed.

## Verification after the single compiler slot is available

Run the same command from each worktree, using separately identified target directories and identical toolchain/profile/environment:

```sh
cargo test --locked --release -p nazo-state-server --lib replication::effects::tests -- --test-threads=1
```

Both tests are expected to pass on both versions; they are semantic oracles, not a performance claim. The first holds a mutable borrow of the collector TLS while inactive scopes are constructed, observed, finished and dropped; a strict Engine forbids metadata and publication calls. It also checks inactive error/unwind nesting and the outer scope's eventual exact frame and key coverage. The second checks active drop, returned error, body unwind, empty finish, script finish, encoding failure, publication panic and successful finish, including restoration before callbacks and owner lifetime through publication.

Broader active replication and persistence gates, equivalent TCP and embedded experiments, CPU/memory data, and final manifest freeze are still required by the root task. No object-size or throughput improvement is claimed here.

## Source preservation and peer review

Machine comparison verified that active observe, active finish/drop bodies (apart from the type name), and the complete encoding/afterimage tail are unchanged. The active begin body merely folds the enabled=true branch after the wrapper gate. Field order remains previous, owner, absent; ActiveCommand::drop restores keys/replacement before the Owner field restores ownership. Command itself has no Drop and can move its Option payload into finalization. The Rc PhantomData still makes the wrapper non-Send.

Peer `/root/current_head_audit` found no source-level semantic blocker and confirmed the tests do not depend on the new representation. Actual runtime and performance results are pending.

## Inherited audit boundary

Panic during active begin before the command guard is constructed is an inherited restoration hazard; this candidate preserves that boundary and the new unwind oracles start after construction. The saved collector is currently a local tuple until the metadata observations finish, so a panicking Engine callback there can discard the saved keys/replacement before an owning guard exists. That separate correctness issue was reported to root and deliberately not hidden in this representation candidate.
