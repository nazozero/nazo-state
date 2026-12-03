# Public API persistence fault controls

These Linux controls use the research ImageStore API, two shards and ordinary files. Each fresh directory starts with a saved 64-byte value. A second process replaces it with 8,192 bytes and calls `save()`. A third opens the directory and checks every value byte. The original instance also checks that a failed save leaves the new value visible in memory, rejects a second save and keeps the exclusive directory lock.

Run with the repository's Rust 1.100.0 toolchain, a C compiler and Python 3. Use `TMPDIR` to choose the volume for the private data and build directories.

```sh
cd research/epoch-image
cargo test --locked --lib
python3 faults/run.py
python3 faults/old-epoch-control.py
```

The runner emits one JSON record per control. The file-size control uses the kernel's per-process limit and checks that a partially written slot stops at exactly 2,048 bytes. Five controls use a process-local interposer to return EIO from a specific libc fsync or rename call during publication. The final control permits all writes. Before the root rename the original root and its 64-byte value remain visible on reopen. A failed directory sync after the rename returns an error to the caller and process-level reopen observes the entire 8,192-byte value in the running kernel. A power-cut test requires a separate restartable device or block fault rig.

The frozen candidate `34057df73f15950b79845f9913d366b32d14efe2` passed 14 unit tests. The tests terminate child processes at five initialization boundaries and seven normal publication boundaries. They exercise prefix closure, TTL equality, cancellation, wrong engine format, damaged files and reclaiming an obsolete 1 MiB slot. The ignored test is the subprocess entrypoint which the parent tests run explicitly. The recorded host results are in `results.jsonl` and `unit-tests.txt`. The recorded candidate source identity is in `source.sha256`, relative to `research/epoch-image`.

The single-read control extracts the frozen commit to a temporary directory and removes only the second epoch read and its retry. It runs the same deterministic TTL test, retaining the clock hook and the once-only application callback. The live marker reaches 1 in both versions. The correct saved cut restores marker 0, while the single-read control restores 1. The exact assertion and source hash are in `old-epoch-control.txt`.
