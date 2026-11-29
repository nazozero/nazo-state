# Process-SIGKILL acknowledgment-prefix result

**All 12 planned cases passed.** All four negative/allowance oracle tests passed.
There were zero failed or unrun cases. This result concerns the current frozen
Nazo candidate, Kevy Embedded 7.0.0, Redis 8.12.0 and Valkey 9.2.1, using their
declared successful synchronous byte-write configurations.

Every owning process was actually terminated by SIGKILL and had exit status
`-9`. The six embedded writers were the killed owners. For the six server cases,
the Redis/Valkey server was killed; the separate writer client then returned
status 1 on disconnect, with that expected error retained in `writer.stderr`.
No graceful shutdown or final manual sync was substituted for the crash.

## Observed cases

Each case has 32 keys and 256-byte values. The table reports the observed complete
ACK prefix and the largest recovered sequence. Every key was checked against its
own last ACK and every recovered value against its complete reconstructed payload.

| Engine | ACK 17: maximum recovered sequence | ACK 257: maximum recovered sequence | ACK 4097: maximum recovered sequence | Cases passed |
| --- | ---: | ---: | ---: | ---: |
| Nazo candidate | 18 | 258 | 4098 | 3 / 3 |
| Kevy Embedded 7.0.0 | 18 | 258 | 4098 | 3 / 3 |
| Redis 8.12.0 | 18 | 258 | 4098 | 3 / 3 |
| Valkey 9.2.1 | 18 | 257 | 4098 | 3 / 3 |

All actual ACK counts equalled their requested cut points: 17, 257 and 4097.
The raw compressed streams contain 17,484 complete ACK records in total. They
have no trailing incomplete records, and their SHA-256 hashes and contiguous
key/sequence order were independently rechecked after execution. All 384 key
positions across the 12 reopens were examined. Cases stopped at ACK 17 recovered
18 present keys; later cases recovered all 32 keys.

Eleven cases recovered exactly one complete write beyond the observed ACK
prefix. This is permitted: the next write may commit before the writer prints
its ACK. Valkey's ACK-257 case had no such extra recovered version. Requiring
equality with the ACK prefix would incorrectly reject those eleven valid cases.
The checker enforces the requested acknowledged lower bound; it is not a general
history-reachability or concurrent linearizability checker.

## Validation and binding

The controller held `/tmp/nazo-state-round5-timing.lock` throughout build, tests
and execution, so these correctness checks did not overlap the timed campaigns.
The target directory was `/tmp/nazo-round8-crash-target`; all actual databases
were under the workspace `/dev/vdb` ext4 mount. Fresh directories and owned
server PIDs were verified. Successful temporary data directories were removed
only after recovery verification; all raw receipts and logs remain.

The four oracle tests reject missing or stale acknowledged values, reject payload
corruption/truncation, reject another key's valid payload, and accept a complete
later unacknowledged value. Q independently reviewed the controller and helper
before the run and found no blocker within this acknowledged-prefix contract.

The pinned compiler was Rust 1.100.0 (`0ef1bc386`, LLVM 23.1.5). Offline dependency
resolution is frozen in `Cargo.lock`. The full compiled source input map was
identical before/after build and after all cases.

| Artifact | SHA-256 |
| --- | --- |
| Nazo `src/store.rs` | `7ecb5f31a1a41a1d499376f44565f7d2b3cb8e3f1e8e39b1e11be01259f00aae` |
| Crash helper `src/main.rs` | `04f849994c3987a06502d6bce51b2a26f4d3e09c3a9a7fa2b131225380cd6487` |
| Controller `run.py` | `3f10a7205ea3480b76ffc662cbebba1cc14a560ca2aa0a86c9ad74784faeb71e` |
| Crash `Cargo.lock` | `111d3f07eeb0a4ebe17300b0339b413cc022f5a1b42514adea5a9691ead72f47` |
| Crash release executable | `1e8eb5381b6e81edf400bb67c4912afd66c4f026882c569e370fe195f4f77c82` |

The build commands, compiler output, test output, full source hashes and actual
executable binding are retained in `build-01/receipt.json` and adjacent logs.
`receipts/sigkill-01/summary.json` binds the exact server executables and versions,
source hashes, all 12 case receipts and the observed filesystem. Each case keeps
the raw stdout stream, ACK ledger, recovery output, server logs and exit statuses.

## Scope of the conclusion

These cases support recovery of all observed acknowledged writes after process
SIGKILL at the selected boundaries. Kernel page cache survives the process kill.
The results do not establish power-loss/device-cache durability, complete I/O
failure equivalence, transaction crash atomicity or performance. They strengthen
the evidence beyond clean reopen without converting those different guarantees
into one claim.

This checker does not disable automatic Redis/Valkey AOF rewriting. It records
and checks the AOF/always and no-skip-fsync-on-rewrite settings actually used, but
makes no no-rewrite or whole-process-tree resource claim. The separate external
performance harness's later rewrite-disabled configuration and new executable
must retain their own source and qualification identity.
