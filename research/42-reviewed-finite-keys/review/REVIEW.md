# Rejected native transaction review

Source-only merge scope: af3f425c13d345e168eddb91dec60ee53baee237 plus the one Err branch in f65cb176e60cd5606b6dc28b0423d1c6422a6fa8. Compared store.rs SHA-256 values are 42fbfe23eae90b58c7a8dc713daeee991f2a7d6bf687644fae517d1574df0053 and 0f1018bd55e54236e7c801525fba64e83c69344e3b292ee4c901b19072e970b3.

The adapter holds declared shard guards through the update and the persistence hook. Entry borrows expire at the callback boundary. The error branch runs once that hook has returned, so the returned error, rejected changes and result are owned independently of the guard vector. Dropping the vector before returning leaves live records, bucket ownership, expiry gates and deadlines intact. No updated state has been published. On success the hook still finishes before publication, and successful publication of the complete write set still precedes unlocking. This diff changes neither record format nor group-commit ordering.

Serialization returning an error leaves the WAL and health flag intact. A failed sync after a successful write can leave a recoverable complete frame. The committer fails closed and rejects access until reopen; failure does not promise rollback on disk. #70 injected EIO after an actual successful fdatasync. Physical power loss and arbitrary device failures were not part of that evidence.

Callback panic happens before the hook or publication. A serializer panic bypasses the normal Err arm and retains the previous cleanup order. Destructors during callback or serializer unwinding can run under a guard. The existing public contract forbids reentrant or panicking native destructors, and excludes interior mutability or external aliases from rollback. The single-panic controls in #70 are robustness observations, not new API guarantees. Double-panic during unwinding can abort. Single-key mutate, successful transactions and their locking, and the storage ABI remain outside the production diff.

## Additional independent controls

Used separate Cargo target directories and Rust 1.100.0 (0ef1bc386, LLVM 23.1.5). No previous test binary is used to infer a comparison. The fixture uses one shard for deterministic overlapping writers and verifies that opening and reopening use exactly the same key and value schema.

| Public-path outcome | af3f425 | f65cb176 |
|---|---|---|
| Competing writer committed and checkpointed while the rejected replacement's Drop was paused | No (250 ms observation) | Yes (before release signal) |
| Same, rejected callback result's Drop paused | No (250 ms observation) | Yes (before release signal) |
| Pre-competing-write WAL bytes unchanged; competing writer reads the original pair and exact live TTL | Yes | Yes |
| After competing Put / Delete and checkpoint, reopen returns 31 with no TTL and the other key absent | Yes | Yes |
| Compiler rejects return of a borrowed resident String from Store and DurableStore | Both rejected on lifetime | Both rejected on lifetime |
| Memory callback returns owned Rc and an independently borrowed str; stored key has been deleted | Pass | Pass |
| Nonblocking one-shard unit control, number of rejected value and result drops observing an unlocked guard | 0 / 2 | 2 / 2 |

Candidate approved for the normal returned-error transaction scope. Earlier reader, EIO, crash and panic evidence is credited to #70. The new workload exercises concurrent mutation and checkpoint during the cleanup window and does not estimate speedups or tail percentiles.

## Reproduce

Run `bash reproduce.sh /path/to/nazo-state /path/to/new-or-empty-output` from this directory. The Git repository must contain both pinned commits. The script checks each commit and source digest, extracts the necessary files into the output directory, and keeps a separate Cargo target per arm. It compiles the public tests against the clean production inputs before injecting the same nonblocking unit control into the two disposable copies. Rust and Cargo 1.100.0 with rustup are required. Set `CARGO_NET_OFFLINE=true` if the locked registry dependencies are cached and network use should be disabled. All gates, compiler diagnostics and the expected unit-test negative control are checked by the script. No benchmark, fault-injection library or binary is distributed.
