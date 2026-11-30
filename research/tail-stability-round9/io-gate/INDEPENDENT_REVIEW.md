# Independent static review of the public I/O witness

This is a source review, not an execution receipt. The reviewer did not compile,
run or modify the helper, shim, controller or production library.

Reviewed SHA-256 identities:

| File | SHA-256 |
|---|---|
| `src/main.rs` | `8e9950c1bbc1d08632028827814593017fe2887f35f980eb15f58b448090eab1` |
| `gate.c` | `77fd72b867514542ec85e41c832839ca40f88acb52c0bdb6425e551b96c8bc96` |
| `run.py` | `edad4a356b6238544d2098de4e66449f4ed4daa278bf8cda39533f703daf6a45` |

## Sound mechanisms

- `Journal::checkpoint` writes `checkpoint.tmp`, calls `sync_all`, renames it,
  then syncs the directory. The shim identifies that actual temporary-file fd
  through `/proc/self/fd` for fsync and the temporary basename for successful
  rename/renameat/renameat2. It gates only the process's first selected boundary.
  A received phase event is required; an unhooked syscall cannot silently pass.
- `before-sync` occurs after replacement bytes have been written but before its
  fsync. Injected EIO is restricted to this phase, so the original WAL remains
  the recovery authority. The later two phases execute the real syscall first.
- The candidate's public read probe runs before a writer is introduced, so its
  observed progress cannot be obstructed by a foreground shard-owning writer.
- Candidate `write_staged` is emitted while the actual transaction owns both
  affected shards. CP2 starts afterwards and cannot encode those keys before
  that writer releases them. On success it must encode version 2. Baseline CP2
  and its writer can instead race after CP1 releases all shards, so version 1
  or version 2 is legitimate there.
- Acknowledgments and serialization events are serialized through a test-only
  mutex and use the same Linux monotonic clock domain as the controller. Every
  recovered payload checks its key, version and all bytes; the two-key pair must
  agree. The test does not treat a finite missing-event observation as proof of
  a particular blocking instruction.
- The three SIGKILL phases demonstrate the acknowledged lower bound after a
  process kill. They do not drop OS page cache or prove physical power-loss,
  device-cache or exhaustive crash-boundary correctness.

## Narrow controller limitations identified

1. Baseline success originally checks only `versions.get(0) == versions.get(1)`.
   This also accepts two absent entries. Tighten it to the two complete allowed
   maps `{0:1,1:1,2:0}` or `{0:2,1:2,2:0}`. The candidate already requires its
   exact three-key map, and final successful recovery is exact in both variants.
2. `Session.close` kills and reaps its owned Popen after ordinary exceptions and
   per-event timeouts; recovery's subprocess timeout also kills/reaps its direct
   child. The Rust helper spawns threads, not child processes. The reviewed
   controller has no explicit SIGTERM handler, however, so abrupt external
   controller termination is not covered by its `finally` cleanup guarantee.
   Stdin/release-pipe EOF generally unblocks the helper, but should not be called
   a verified no-orphan cancellation protocol.

These are review findings about the identified controller bytes, not failures
observed in an experiment. Do not edit a live run's controller identity; record
any later correction and its actual validation separately. Neither finding
changes the reviewed checkpoint ownership/publication protocol.
