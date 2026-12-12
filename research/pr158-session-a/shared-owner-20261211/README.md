# Session A: shared engine ownership and real TCP recovery controls

The common Rust oracle is `crates/nazo-state-server/tests/sync_group_recovery.rs`.
It uses only the standard library and is also collected by Cargo as a service
integration test. `NAZO_SERVER_UNDER_TEST` can select a frozen existing server;
`NAZO_TEST_DATA_ROOT` can select the test filesystem. These are test inputs,
not product configuration.

## Current verified baseline

The exact clean service source is `3207c15d75d926846fde6d3e368d4de81a4dca3d`.
Session C's frozen full-default ci-release server was reused, after independently
checking its ELF hash. Rust is 1.100.0. This profile retains ThinLTO/debug=1/core
CGU=1 and overrides service CGU=128; it is not the untouched default release.
`parent-receipt.json` records the actual source, binary, driver, command and log
hashes. The parent passed all 48 isolated controls. Runtime elapsed time only
records the correctness invocation; it is not a performance measurement.

The matrix is sync/group-enabled, sync/group-disabled, and sync-group; each
runs ACK-only and explicit NZSYNC; each has independent cases for 4096, 16384,
65536 and 65537 byte values and for same-key and independent-key writers. Four
connections each perform three ordered writes. Values carry writer/wave/width
identity and all bytes are checked. Eligible values are ordinary raw strings
whose first byte is ASCII. The 65537 byte case lies outside SyncGroup's range.

Each case immediately kills its own server after validating replies and the
last value, then starts a fresh process on the same native storage and compares
all bytes again. No later SET or different-width control can synchronize an
ACK-only case. The same-key final value must be one of the writers' final
values; the test does not invent a total order among concurrent ACKs.

These controls demonstrate process-interruption recovery with a healthy OS.
They do not prove power-loss durability, force/measure actual coalescing, or
replace existing WAL/syscall fault and publication-order gates. They do not
establish the candidate's correctness or performance before it is run.

## Review corrections retained

The first draft passed six combined cases (`superseded-v1-*`). Review found
that later direct writes could synchronize earlier eligible writes; that draft
is not counted as the isolated ACK-boundary matrix. It also had a fixed-size
start barrier which could strand workers if a later thread failed to spawn.
The current oracle gives each worker a channel; dropping the start senders on
unwind lets existing workers exit. The six old results are retained with their
original source hash and explicitly superseded. No old result is relabeled as
one of the current 48 cases.

## Architecture candidate, not yet runtime-accepted

Three independently reviewed relocations move shared snapshot/wire/replay
helpers out of Replication, move service setup and WAIT into runtime and
acknowledgement, and give hash slots and shard topology neutral modules. Their
90 recorded checks compare source bodies and order, not executed product tests.
The small source bundle preserves the original port commit identities; current
A-branch commits additionally maintain this repository's source manifest.
Cargo features and all retained functions are unchanged at these stages.

The subsequent owner/view change retains owned `Persisted<SYNC>` and its original
store/group/flag field order. A crate-private `EngineSource` GAT projects
`PersistedView<'a,SYNC>`, the single persistent Engine type shared by TCP and
EmbeddedCommands. Existing Engine types get identity projection. Original
Arc/Weak ownership, registration order, errors, WAL publication and guard bodies
remain. Views are constructed in the owning worker/callback scope; they cannot
escape into static worker captures. A real callback-unwind/reopen test was
added to the existing private persistence tests, but has not yet run.

The projection adds no allocation, dynamic dispatch or Arc reference-count
operation itself. This is not a zero-runtime-cost claim: TCP's new store
indirection and merged code generation/constant propagation must be measured
in complete builds. Function relocation can also affect layout; no throughput,
P99, CPU, RSS or binary-size gain is claimed. The integrated owner diff was
independently checked after resolving the runtime/follower/reactor overlap;
both ATOMIC_COMMANDS decisions and original initialization order remain.

This checkpoint does not include Session D's lazy worker lifecycle branch.
When combining it, retain the real backend Arc for lazy dispatch, project the
view within the whole reactor loop, and preserve D's receiver/completion/release/
wake ordering. Full and reduced capability compilation, persistence/fault gates,
Lua Rust panic, distributed callback tests, and isolated full-feature TCP plus
Embedded performance are still required before this architecture is accepted.
