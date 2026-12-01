# F: durable reader-reservation prototype

2026-12-01. Research only, based on `af3f425c13d345e168eddb91dec60ee53baee237`.
This branch does not change the production baseline or establish a performance adoption decision.

## Question and minimal intervention

The prior S3/S4 ordinary-memory measurements failed their guard, but their
`Store` source and ordinary client were byte-identical to baseline. A persistence
queue or policy did not run in the ordinary backend. The measured differences
therefore require runtime/build/environment attribution, not deletion of an
imagined ordinary persistence operation.

There is a concrete separate cost on the strict-durable path: a writer keeps its
shard write guards during user computation, encoding, group-commit wait and real
I/O. Readers of unchanged old values are excluded even though none of those
stages mutate the table. This prototype retains writer exclusion with existing
upgradable-read guards and postpones exclusive ownership until publication.

`Store`, `Shard` and `Record` gain no fields. Ordinary `mutate` and `transact`
select a monomorphized `Exclusive` policy with the original write-guard type.
Ordinary `change_expiration` is unchanged. Only `DurableStore` selects
`ReaderReservation` or its specialized expiration helper. WAL, Committer,
serialization, failure health checks, ACK order and public method signatures are
unchanged. No S4 batching threshold, P2 fair unlock or A2 early publication is
combined with this intervention.

## TTL counterexample and conservative fallback

Unconditional reader reservations are incorrect for the existing exact TTL
contract. Let the old value be 7 with deadline d. A writer observes it live at
t0 < d and stages non-expiring 8. Its I/O lasts past d. If a reader can return
None after d but before publication, neither serial order explains the result:
writer-before-reader predicts Some(8); reader-before-writer predicts the
writer's callback observing absence rather than 7.

The production prototype therefore checks every declared record's existing
`expires_at`. If any is Some, all reservations are upgraded before the callback
and before the shared transaction `Instant::now()`. This includes Keep read
dependencies and conservatively includes already-expired resident records.
It reuses the located bucket indices and performs no new key hash or table
search. The ordinary path retains its original time observation point before
bucket lookup. A deterministic logical-time counterexample test preserves the
reason for rejecting the unconditional design; it does not install that design
in production code.

New TTLs staged against non-TTL/absent records can still publish after their own
deadline, as in baseline: publication may make the key immediately absent.
There is no old autonomous expiration that invalidates the callback's input.

## Protocol and native lifetime

1. Hash declared keys and acquire one guard per distinct shard in increasing
   shard order. Reserved guards exclude other upgraders and writers.
2. Inspect existing deadlines. On any TTL, upgrade the entire set before
   observing logical entries or invoking FnOnce.
3. Invoke user code exactly once, stage changes, encode and complete the existing
   strict journal commit. An all-Keep operation does not enter the journal.
4. Upgrade every remaining reservation before applying any change. The table
   and bucket indices cannot have changed while writer reservations were held.
5. Publish the complete change set. Release all guards before retiring prior
   native keys/values using the unchanged retirement code.

Readers may borrow the old value during the non-TTL preparation/I/O phase.
Upgrade waits until those references are released and blocks new readers from
indefinitely postponing the upgrade. Error and unwind paths publish nothing.
Existing `Hash`/`Eq`/Drop restrictions and the exclusion of interior-mutability
and external-alias mutations from rollback remain unchanged.

No unsafe code is introduced. `Store`/`DurableStore` auto-trait fields remain
unchanged: sharing the store still requires K and V to satisfy the underlying
RwLock's Send + Sync requirements. A V that is Send but not Sync can be used
locally or moved with its store, but cannot thereby be shared for concurrent
access. The tests retain local `Cell<u64>` support; no new blanket Sync bound is
added to the public methods.

## Checkpoint, maintenance and lock order

Checkpoint retains the baseline increasing-order exclusive acquisition of all
shards before journal ownership. Reservations are acquired in the same order;
all upgrades happen only after all reservations are held. A waiting checkpoint
cannot own a later shard while waiting for an earlier one, so it cannot form a
cycle with a transaction that already owns an earlier reservation. An updater
already owning all its reservations does not require any new reservation to
upgrade; old readers only hold read guards and may not re-enter the store.
The directed test exercises both checkpoint-first and reservation-first
arrival orders. It models the exact unchanged checkpoint lock acquisition,
not device-I/O timing.

Sweep and shrink acquire one exclusive shard guard at a time. They cannot
remove or relocate a table entry under an active reservation, and do not hold
one shard while acquiring another. Checkpoint, sweep and shrink can still
delay writers; this prototype neither changes nor promises bounded scheduling
of those operations. Existing maintenance, native retirement, TTL, recovery,
SIGKILL and I/O-failure tests also run against the changed durable adapter.

## Costs and limits

- On this x86_64 compiler target, write guard = 8 bytes; reserved guard = 16
  bytes. The existing transaction `(shard id, guard)` allocation grows from 16
  to 24 bytes per declared capacity slot on the durable specialization. There
  is no second guard vector and no change to ordinary guard element size.
- Durable preparation adds existing-deadline inspection, an enum tag on guard
  access, and an upgrade atomic operation for each acquired reservation.
- Existing TTL operations conservatively upgrade before user code, gaining no
  I/O reader concurrency while still paying preparation/upgrade overhead.
- Readers that hold references until publication can delay the final upgrade;
  no wait-free or lock-free claim is made.
- Same-shard writers remain serialized and parking_lot's default unfair unlock
  remains. P2's writer handoff issue is not solved.
- Two WALs, a different ACK contract, global-sequence removal and async recovery
  dependencies are outside this prototype. It is not a fusion of the candidates.
- The protocol tests establish the tested schedules and invariants. They are
  not hardware power-loss certification or evidence of throughput/tail gains.

## Validation completed

Exact toolchain: Rust 1.100.0, Edition 2024; `compiler.txt` records `rustc -Vv`.
All Cargo commands used offline cached dependencies and the pinned compiler.

| Gate | Result |
|---|---|
| `cargo check --offline --all-targets --all-features` | passed |
| New reservation protocol tests | 9 passed |
| `cargo test --offline --all-features` | 90 passed, 5 ignored actor entry points |
| `cargo test --offline --no-default-features` | 42 passed |
| `cargo clippy --offline --all-targets --all-features -- -D warnings` | passed |

New tests cover old-state reads while callback and commit gates are held,
writer exclusion, no premature return, exactly-once callback, all-shard
upgrade-before-publication, TTL and Keep fallback, the rejected TTL history,
commit errors, user/commit panic, expiry-gate preservation, checkpoint ordering,
and local Send-but-not-Sync values. The gates use channels and actual guard
availability rather than a timing claim based on sleeping.

The initial test compilation exposed receiver capture and private-error Debug
issues in test code; those were fixed before execution. The first formatting
attempt lacked RUSTUP_HOME and was interrupted during a toolchain query; every
successful check used the preinstalled pinned toolchain explicitly. Neither is
counted as a performance experiment. No benchmark was run by this agent.

## Reproduce correctness

Set PATH, RUSTUP_HOME, CARGO_HOME and RUSTC to the installed Rust 1.100.0, then run
the commands in the table. The successful complete logs are preserved beside
this report. SHA256SUMS binds source, toolchain receipt and those validation
outputs. Performance scheduling and adoption belong to the root #42 study.
