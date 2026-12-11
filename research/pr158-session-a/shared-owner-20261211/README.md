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
