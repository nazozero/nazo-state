# Process-crash acknowledged-prefix check

This is an independent correctness check for the current successful synchronous
write configurations of Nazo, Kevy Embedded 7.0.0, Redis 8.12.0 and Valkey 9.2.1.
It has no performance workload or timing claim. It does not modify the frozen
external benchmark.

The first fixed execution passed all 12 process-kill cases and all four recovery
oracle tests. See [RESULTS.md](RESULTS.md) and the retained receipts for the exact
source, binary and case binding.

The final helper additionally passes strict Clippy after removing one redundant
unit expression. [LINT_REBIND.md](LINT_REBIND.md) binds that revised source to a
new release ELF, four newly passed oracle tests and twelve newly passed SIGKILL
cases. The original source, ELF backup and original receipts remain separate.

## Contract and failure boundary

Each fresh case writes 32 keys in a fixed round-robin sequence. Every write has
a globally increasing `u64` sequence number. Its 256-byte payload includes magic,
key identity, sequence, deterministic changing content, and an FNV-1a checksum.
Only after the public write API returns success does the writer print and flush
`ACK key sequence` to its parent. Nazo uses `DurableStore::insert`; Kevy uses the
fixed reference configured with `AppendFsync::Always`; the owned Redis/Valkey
server uses AOF and `appendfsync always`, read back through `CONFIG GET`.

The controller sends **SIGKILL to the owning embedded writer process or the
owning Redis/Valkey server process** when it observes ACK prefix 17, 257 or 4097.
It requires the killed owner's exit status to be `-SIGKILL`. It does not perform
a graceful shutdown, extra fsync, checkpoint or snapshot before this kill. The
server client remains alive long enough to consume its successful replies or
report its disconnect. Every complete ACK remaining in the writer pipe is
drained into the ledger; the target prefix is not a reason to discard later
ACKs already emitted. The raw stdout stream is retained in compressed form.

The same data directory is then reopened. For each key, the recovered sequence
must be at least its last acknowledged sequence. Missing keys are allowed only
when that key has never been acknowledged. Every recovered value, including a
value with no acknowledged write, must have the correct key/sequence relation
and equal the complete reconstructed 256-byte payload. A committed write that
had not yet produced an observed ACK may survive; that is valid and is reported.

This checks process-crash recovery of acknowledged writes. The kernel and its
page cache survive SIGKILL. The check does **not** establish power-loss or
device-cache durability, arbitrary I/O-error equivalence, multi-key transaction
crash atomicity, or performance. The frozen benchmark's clean-reopen checks
remain separate evidence. No result is claimed until the case receipts exist.

## Isolation and retained evidence

All persistence directories are fresh directories under `/workspace` (the
workspace ext4 filesystem). No existing store or server is used. Servers bind
only to localhost on a selected ephemeral port. Before mutations, the helper
verifies `INFO server`'s process ID equals the controller's child PID, verifies
the effective persistence configuration, and verifies the canonical data
directory. Only controller-owned `Popen` children are signalled.

`run.py` always plans the same 12 cases: four engines times three cut points.
It continues to the next case after a recorded case failure; setup failures and
unrun cases remain visible. Each case keeps the ACK ledger, compressed raw
stdout, stderr, server startup logs, full recovery output and a JSON receipt.
Successful temporary databases are removed after verification unless
`--keep-data` is passed. Failed databases are retained. The summary records
source hashes before and after the run, exact binary hashes and server versions.
These are correctness receipts, not benchmark samples.

## Reproduction

Build and execution must take the research workspace's shared timing lock so
they cannot overlap timed performance runs. Use the pinned Rust 1.100.0 toolchain
and the existing offline cargo cache. Keep the target directory in `/tmp` and
the data directory under `/workspace`.

```bash
flock /tmp/nazo-state-round5-timing.lock cargo build --release --locked --offline --manifest-path research/42-complete-engine-round8/crash/Cargo.toml
flock /tmp/nazo-state-round5-timing.lock python3 research/42-complete-engine-round8/crash/run.py \
  --binary /tmp/nazo-round8-crash-target/release/nazo-crash-r8 \
  --redis /workspace/scratch/7aa62d3af272/redis-8.12.0/src/redis-server \
  --valkey /workspace/scratch/f24e11454917/toolchain/valkey-9.2.1/src/valkey-server \
  --out research/42-complete-engine-round8/crash/receipts/sigkill-01
```

Set `CARGO_TARGET_DIR=/tmp/nazo-round8-crash-target` and the pinned toolchain/
cache environment before that command. The `--out` directory must not already
exist: a repeat creates a new evidence directory instead of replacing failures.
