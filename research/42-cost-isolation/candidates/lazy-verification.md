# Lazy persistence deadline clocks: implementation handoff

- Branch: `research/42-lazy-deadline`.
- Commit: `feccef1ebca029e18aee2b2c4c70ad1b46bfc88f`.
- Parent: production `af3f425c13d345e168eddb91dec60ee53baee237`.
- Worktree: `/workspace/scratch/47458dd4d978/lazy-deadline`, clean at handoff.
- Only committed file: `src/durable.rs`.
- File SHA-256: `272d39c8efaf476950c3a59f69a29e0e7a5a655bb9d98aa20b2db1c0ae4f4ead`.
- No new dependency, public API, feature, queue, worker, shared atomic, or native Store change.

## Change and proof boundary

Single-key Put without a deadline, Delete and cancellation of expiration no longer read the wall/monotonic encoding clocks. TTL-bearing Put still reads one ordered `(SystemTime, Instant)` pair. A transaction shares one lazily acquired pair across all TTL-bearing changes and never samples clocks if none has a TTL. `Keep` still produces no operation; elapsed deadlines still encode Delete; wall-clock overflow still returns `InvalidData` before append/publication. The serialized operation enum and journal framing remain unchanged. Recovery and checkpoint retain their existing eager cold-path clocks.

The generic test-injected clock factory is stack-local and statically dispatched; there is no production counter or global instrumentation. This establishes an exact removed operation, not measured performance gain. It also does not remove the native Store's independently necessary liveness clock read for a record that actually has a TTL.

The sample point moves from the beginning of the protected encoding block to its first TTL-bearing Put. Both occur after the protected callback and before publication. A fixed pair remains shared for the whole transaction; no stronger promise about an exact machine-instruction sampling instant existed. All native guards, callback execution, ownership transfer, failure timing before admission, and sync-before-publication remain in place.

## Validation performed (Rust 1.100.0, Edition 2024)

Environment:

```text
PATH=/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin:/usr/bin:/bin
CARGO_HOME=/workspace/scratch/f24e11454917/toolchain/cargo
RUSTUP_HOME=/workspace/scratch/f24e11454917/toolchain/rustup
CARGO_TARGET_DIR=/workspace/scratch/47458dd4d978/lazy-deadline-target
```

| Command | Result |
|---|---|
| `cargo test --offline --all-features` | 84 passed, 0 failed, 5 ignored, including 2 doctests |
| `cargo clippy --offline --all-features --all-targets -- -D warnings` | Passed |
| `cargo fmt --all -- --check` | Passed after formatting |
| `git diff --check` | Passed |

The 5 ignored tests are existing subprocess/external acceptance entry points. Included suites exercised transaction serialization failure, no partial publication, TTL cancellation/renewal, recovery, native ownership, process kill and existing journal errors. No external directory-sync acceptance, new power-cut test, release test suite, or performance workload was run by this implementation task.

Three new private-helper tests establish: (1) a clock factory that panics is never called by untimed Put/Delete/Keep/cancel or an untimed transaction, with unchanged Postcard slice wire bytes; (2) a transaction containing multiple deadlines and an exact-now expiration samples exactly once and decodes the expected absolute deadlines/Delete; (3) the platform wall-time upper limit causes the same overflow error for a future deadline, while an already-expired value still encodes Delete.

Initial development observations retained: the first narrow test run had 29 passed/2 failed/2 ignored because two new golden-byte fixtures serialized a fixed Rust array, whose Postcard encoding intentionally omits the slice length. The real append API accepts a slice. Changing the fixtures to slices fixed them; no production change was required. A first `cargo fmt` without RUSTUP_HOME attempted toolchain synchronization and was interrupted; setting the installed RUSTUP_HOME avoided downloads. No benchmark results were generated or discarded.

## Porting to A2, if later warranted

Do not cherry-pick the complete baseline `durable.rs` over A2: A2 has shared recovery helpers and `pub(crate)` visibility changes. Port only the clock factory, shared `encode_put` and transaction-encoding helper plus call-site edits. A2 `AsyncStore::change`, `transaction` and `set_expiration` can call these shared helpers before `bounded_encode`/`try_append`; retain A2's exact admission, receipt and worker logic. No A2 performance, failure or composition result follows from this baseline-only patch. The root should decide adoption after its finite source-matched performance control.
