# Durable syscall failure checks

This independent Linux harness uses the public `DurableStore` API and a small
`LD_PRELOAD` shim. It does not change production code or replace the journal with
a mock. Setup is acknowledged before the shim is armed, and every case must prove
that its selected syscall injection actually fired.

Run with Rust 1.100.0 and a C compiler:

```sh
python3 research/persistence-minimum-cost/tests/run.py \
  --work-dir /absolute/scratch/persistence-faults \
  --target-dir /tmp/nazo-persistence-fault-target \
  --output /absolute/scratch/persistence-faults/results.json
```

The runner builds offline using the crate lockfile. The scratch directory stores
the shared library, binary and temporary state files; no binary or WAL belongs in
the repository. No performance data should be collected concurrently.

`--target-dir` puts Cargo build output on a different filesystem; actual WAL
files always remain under `--work-dir`.

Each of the append and checkpoint paths is exercised with a short `writev`
inside the 20-byte frame header, exactly at its boundary and inside the payload;
`EINTR`; a zero-byte write; immediate `EIO`; and `EIO` after a genuine partial
write. Separate checks fail append `fdatasync`, replacement-file `fsync`, rename,
and post-rename directory `fsync`.

Four further cases include the actual `src/journal.rs` via a Rust `#[path]`
module, rather than copying it or adding production hooks. Six independent
frames, including empty payloads, span two write chunks. The shim cuts a write at
the first frame boundary and inside the third payload, retries a cross-frame
short write, fails after two complete frames, or allows the first four-frame
chunk and fails the second. Recovery must keep the previously acknowledged
prefix and exactly the complete transaction-frame prefix written before the
failure. A subsequent append and reopen checks the repaired file offset. The
original 18 public-API cases are retained, for 22 cases in total.

Short writes and interrupted writes must finish successfully. I/O errors and a
zero-byte write must fail closed. The poisoned handle rejects reads, prepared
reads, mutations, transactions, cleanup and checkpoint, never invokes their user
callbacks, and retains its directory ownership. On reopening, previously
acknowledged data must remain exact; the interrupted two-key transaction is
entirely absent or entirely present. A complete frame whose sync failed may
reappear because its bytes can remain in the kernel cache. Recovery then supports
a new successful append and checkpoint, checked again after reopening.

These tests exercise the real kernel write path and real sync calls except for
the one deliberately failed call in each scenario. They do **not** evict the
kernel cache, emulate a controller losing power, prove a device's persistence
guarantee, or exhaust concurrent schedules. Existing process-kill tests and
frame-corruption/tail tests remain complementary evidence.
