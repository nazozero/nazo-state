# Prefix-frame syscall controls

These controls are separate from the frozen `persistence-minimum-cost/tests`
suite. They exercise the current production source, not a copy with relaxed
privacy or injected production hooks. The journal-only cases import
`src/journal.rs` and construct frames using its actual `PreparedFrame::encode`.
Fixed byte arrays and the unit value provide known raw payloads without
exposing a raw-frame constructor outside `cfg(test)`.

The 23 planned cases are:

| Path | Cases |
|---|---|
| Public atomic transaction, contiguous `write` | Short writes at 7, 20 and 23 bytes; EINTR; zero progress; EIO; partial write followed by EIO |
| Public checkpoint, unchanged `writev` | The same seven write faults |
| Sync and namespace | Append `fdatasync`; checkpoint file `fsync`; rename; post-rename directory `fsync` failure |
| Multiple independent frames | Short write at the first frame boundary; short write across two frames; error in the third frame; error at a second four-frame chunk; error at the final single-frame chunk after a successful four-frame chunk |

The shim performs bounded real kernel writes and verifies that the selected
fault fired. Public cases verify all bytes of old or complete new atomic state,
fail-stop behavior after uncertain I/O, retained directory ownership, recovery
and subsequent write/checkpoint progress. The five-frame batch specifically
checks the `writev` to `write` transition. Complete unacknowledged frames may be
recovered; partial transactions may not.

Run only while holding the project's shared timing lock, outside performance
measurements:

```sh
python3 research/persistence-regression/faults/run.py \
  --work-dir /absolute/workspace/path/prefix-fault-data \
  --target-dir /absolute/build/path/prefix-fault-build \
  --output /absolute/evidence/path/prefix-faults.json
```

`run.py` records production and harness source hashes, binary/shim hashes,
the exact planned matrix, each observed injection and any nonzero child exit.
It builds with Rust 1.100.0's pinned project toolchain, locked dependencies and
offline resolution. These are process and filesystem fault controls, not
physical power-loss or hardware-cache validation. No performance conclusions
may be drawn from this instrumented executable.
