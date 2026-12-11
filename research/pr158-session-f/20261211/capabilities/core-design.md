# Core replication capability: static handoff

## Status and authority

Session F / replication_audit prepared this bundle without writing either shared
source tree, running Cargo/rustc/tests, committing, pushing, or publishing a PR
comment. Its `before` files came from `capabilities-f` at base
`256f8cabf863a2a7dc38b1aaa0d19b3c15014f04`, including the already prepared server
capability Cargo graph. `after` is a sparse source snapshot, not a buildable
checkout. Root applies the patches to its complete tree and owns verification.

A approved the exact boundary in
[comment 7617163408](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7617163408).
The graph is:

- core `replication = []`, included in core default features;
- server `replication = ["nazo-state/replication"]`;
- server `cluster = ["replication"]`;
- server Sentinel remains independent;
- Search, JSON, TimeSeries and persistence do not enable either distributed
  service capability.

Default behavior is preserved. A caller explicitly compiling core without the
feature cannot call a silent no-op replica setter: that API is absent.

## Production changes

| File | Closed boundary |
| --- | --- |
| `Cargo.toml` | Add the empty core capability and include it in defaults. |
| `crates/nazo-state-server/Cargo.toml` | Map the existing service capability to the core feature. |
| `src/native/mod.rs` | Gate the trait default method, the forwarding macro, ByteStore implementation and PersistentStore implementation of `native_set_replica_mode`. The macro's actual implementors are `&B` and `Arc<B>`. |
| `src/database.rs` | Gate the `Keyspace<B>` setter delegate. |
| `src/native/published.rs` | Gate the `PublishFirstStore<SYNC>` setter implementation. |
| `src/durable.rs` and `src/durable/publish_first.rs` | Gate the two `native_expiry_replica` internal delegates. |
| `src/native/field_expiry.rs` | Gate `Scheduler.replica`, its initializer, ByteStore setter/getter, and the role reads in active expiry, lazy expiry and scheduled ordinary expiry. |
| `src/native/bitmap.rs` | Preserve the node-local roaring default; gate only its replica-mode read. |

The enabled branches preserve their original short-circuit order and acquire
ordering. The disabled branches contain no role atomic load and no replacement
stub. The Scheduler still owns ordinary expiry, pause and producer-IDMP state;
its running guard, deadline queues, rebuild handling and callbacks are unchanged.
This does not assert a particular struct-size reduction: padding can absorb a
field deletion. No throughput, P99, CPU or memory improvement has been measured
for this bundle.

All neutral replay APIs and guards remain outside this core feature. Root must
also restore the earlier server replay gates as listed in `REPLAY_RESTORE.md`.
No WAL format, RDB format, snapshot schema, TTL rule, observation publication or
commit ordering is changed here.

## Existing test preservation

Only existing replica-specific sections become visibly `#[cfg]`-gated. The
surrounding ordinary assertions still run without the feature:

- `src/native/tests.rs`: replica tails of active hash expiry and client pause;
- `src/native/set/tests.rs`: replica suppression/promotion tail;
- `src/native/search/order/tests.rs`: replica prelude of indexed expiry;
- `tests/key_publications.rs`: the final replica miss fixture and true-replica
  case of the conditional physical-row replacement matrix;
- `tests/stream_idmp.rs`: the three true-replica cases. Every false-replica
  active/pause combination and the actual producer cleanup assertions remain.

No whole neutral test is disabled just because it previously shared a function
with a replica assertion.

## New behavioral oracles

`tests/replication_capability.rs` adds:

1. An always-enabled native test for ordinary active/lazy expiry, pause/resume
   and implicit roaring policy, through ByteStore, Arc and logical Keyspace.
   Expired set members have absolute deadline `1`, so there is no sleep-based
   timing assumption.
2. A replica-only delegation test through ByteStore, `&B`, `Arc<B>` and
   `Keyspace<B>`. It proves logical misses retain physical expired members on a
   replica, sweeps cannot delete them until promotion, implicit roaring is
   suppressed, explicit conversion remains valid, existing roaring remains
   valid, and promotion preserves an explicitly disabled active scheduler.
3. A persistence-only test covering both const SYNC values and both ordinary
   and PublishFirst stores. It performs the relevant native policy checks,
   drops each store, reopens its WAL, and checks bitmap contents and expiry
   results. Replica checks are explicitly gated; neutral checks always execute.

These are prepared oracles, not reported passes. Existing field-expiry,
key-publication, Search expiry, producer-IDMP, physical-replay, bitmap and
durability tests remain required regression coverage.

## Feature-union and API absence fixture

`tests/fixtures/replication_feature_union` is a separate workspace. Both direct
dependencies have defaults disabled; its own default `core-replication` maps
only to `nazo-state/replication`. There is no service replication feature in
this fixture. Local Rust Lua patches are inherited explicitly.

The unconditional setter call in its library is a compile witness. Positive
tests exercise actual native replica expiry/bitmap policy alongside actual
EmbeddedCommands with no replication controls. They also retain ordinary WAIT,
Lua local publication when `redis.set_repl(0)` is used, and Write/Sync reopen.

The fixture includes a **lock seed** copied from the repository's Cargo.lock
with its fixture-root package added; all existing package versions/checksums are
preserved. It has been parsed as TOML, but has not been normalized by Cargo.
After applying to a complete tree, root must first run the following offline
resolution step, review and commit any normalization, then use `--locked`:

```sh
cargo metadata --offline --manifest-path tests/fixtures/replication_feature_union/Cargo.toml --format-version 1
cargo test --locked --manifest-path tests/fixtures/replication_feature_union/Cargo.toml
cargo check --locked --manifest-path tests/fixtures/replication_feature_union/Cargo.toml --no-default-features --lib --message-format json
```

The last command is expected to fail **specifically** with E0599 at the fixture's
`native_set_replica_mode` call. A resolver, dependency, unrelated source or
toolchain failure is not evidence of API absence. Its preceding positive build
must pass. Actual Cargo metadata/artifacts must show core `replication` enabled
and server `replication`, `cluster`, and `sentinel` absent in the positive run.
The CI-harness agent `sentinel_audit` has been given this contract and will reuse
this fixture rather than adding another.

Root should cover core no-default, core replication-only, core default,
core persistence without replication, and core persistence with replication;
Search/key-watch regressions need their ordinary feature combinations too.
Service default, service no-default, replication-only, cluster-only and
Sentinel-only configurations are part of the wider capability harness.

## Applying the bundle

- `production.patch`: the nine production/Cargo files;
- `existing-tests.patch`: only the five existing test-file adaptations;
- `new-oracles.patch`: the native test and separate fixture;
- `complete.patch`: all of the above in one patch.

The manifest records exact before/after hashes and patch hashes. Rustfmt was
run only on the sparse `after` files with `skip_children=true`; no executable
validation has taken place here. Root should run `git apply --check` against
the current complete tree before application and retain the neutral replay
restoration as a distinct reviewable change.
