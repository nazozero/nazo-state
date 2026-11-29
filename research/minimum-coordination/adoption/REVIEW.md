# Final adoption candidate: rejected native value Drop after unlock

This final candidate is intentionally separate from the source frozen for the
round-seven measurements. It contains only the occupied conditional-insertion
destruction change. The transaction guard-array, Fair, Mutex and Parked controls
are not included.

## Exact scope and provenance

The patch starts from Baseline commit
`306d40af3cbf2fa591ddc7735064078ce2000903` and changes only
`Store::insert_if_absent` and `DurableStore::insert_if_absent`: eight inserted
lines and four removed lines across `src/store.rs` and `src/durable.rs`.

Patch: [`rejected-candidate-drop.patch`](rejected-candidate-drop.patch).
SHA-256: `ba6d2eaa5b5feb7759dd0030bb2d522154a5686ab7d78480d017f6c7b94aa810`.
The patch was rendered from the exact tested detached checkout, and a reverse
apply check passed. [`VALIDATION.json`](VALIDATION.json) binds the patch, test
sources, compiler, tested Store/durable sources and executed checks.

The root agent selected the expression-based implementation. The contract
agent generated the mechanical patch and adapted/executed the tests. The
separate prior-art/cost agent independently reviewed the return-value and
destructor scope argument against the actual Baseline `mutate`, `update`,
durable `change` and durable `update` sources. This is internal cross-review;
it is not an external audit or an independent performance replication.

## The smaller implementation

The existing `update` result parameter R can transfer ownership out of the
protected callback. An occupied key returns `Change::Keep` and `Some(value)`;
an absent or expired key returns `Change::Put` and `None`.

Memory mode consumes the result with `.is_none()`. Durable mode uses
`.map(|unused| unused.is_none())`, preserving `io::Result<bool>`.

There is no outer mutable Option, take/unwrap path, new public API, lock mode,
queue, reclamation protocol or shared counter. The patch introduces no clone,
Arc operation or allocator call. Rust ownership movement can still move the
value's representation; this is not a claim that every machine-code byte copy
or return-value cost disappears. The native Vec/String buffer identities are
checked by the targeted tests.

### Why rejected V is outside the shard guard

For the occupied path, `Store::mutate` first constructs its result containing
R=`Some(value)`, then drops its local table guard while leaving the function.
`Store::update` returns that owned R after `mutate` has returned. Only then does
the outer `.is_none()` borrow the temporary Option; the temporary is destroyed
as the expression's scope ends. Its native V is therefore destroyed after the
guard has ended and **before a normal `false` return completes**.

In durable mode the `.map` closure runs only after durable `update`/`change`
has returned. The closure's `unused` argument owns the Option and drops its
contents before the closure/map returns. Thus a normal `Ok(false)` also waits
for the rejected object's destructor to finish. A destructor panic does not
produce a normal false result; the existing no-panic/no-reentrancy destructor
contract is unchanged.

Accepting a candidate moves it directly into the original Change::Put path.
The existing callback invocation count, expiry decision, native replacement,
old-value handling, serialization, append/sync and publication paths remain.
Keep still performs no journal append. Existing journal health checks remain
in their original methods; the final check now precedes the rejected Drop
because the rejected owner is carried out as R. No API promises that a separate
concurrent journal operation cannot fail after a successful health check.

The improvement applies to an **unaccepted occupied-key candidate**. It does
not move an already staged value's destruction out of `mutate` after an encoding
or commit error, or move arbitrary callback-created destructors out of their
callback scope.

## Targeted native validation

Validation used a fresh detached Baseline checkout at
`/workspace/scratch/e32b55ff602b/adoption-validation`, with only this patch
applied to production source. The earlier frozen candidate files, control
modules, measured executables and measurement data were not changed.

Three memory tests target the actual `nazo_state::Store` rather than a copied
control type. Two adapt the relevant earlier native-contract cases; the third
covers the changed conditional-insertion branches:

- Pause a borrowed native value, verify another shard can progress, and check
  that owning removal follows the callback's final value access. Native buffer
  identity remains unchanged and every object is destroyed exactly once.
- Pause the rejected candidate's destructor and require a different key in the
  same shard to complete before releasing it. The inserting caller explicitly
  checks a completion flag set at the **end** of that destructor before it
  accepts the returned false result.
- Accept a new non-Clone value, reject a replacement of that occupied key,
  transfer the existing value out as owned V, then replace an expired value
  using conditional insertion. Exact object counts, contents and buffer
  identities are checked throughout.

The archived durable test was adapted with the same destructor-finished flag.
It uses a single shard, pauses a rejected native Vec/String value's Drop,
verifies rejection leaves the WAL length unchanged, and completes a same-shard
read and synchronous write before releasing Drop. `Ok(false)` is checked only
after that destructor has finished. Accepted insertion, all five original
native deaths and the exact recovered state are verified. Serialization skips
only the test's counters and pause/completion capabilities.

**Results:** all four targeted tests pass in debug and release with all
features; strict targeted Clippy and `cargo fmt --check` pass. Timeouts only
bound failed positive progress witnesses; they do not establish that a thread
reached an invisible internal lock instruction. The filesystem recovery test
is not a device power-loss experiment.

## Adoption claim

The demonstrated benefit is narrower exclusion: another operation on the same
shard can progress while an unaccepted native candidate is being destroyed.
The conditional-insert caller still pays the whole synchronous destruction
cost before its normal return. Native ownership and ordinary state semantics
are retained.

This final shorter R-based patch was **not** used for the frozen round-seven
performance campaign. No throughput, CPU, RSS, or P95/P99/P99.9 improvement or
non-regression is asserted for it. In particular, the measured guard-array
control is not part of this adoption patch and supplies no performance claim
for it. Ordinary read/update/transaction source and lock policies are unchanged.
