# Native server release with profile feedback

This optional entry point leaves ordinary Cargo builds unchanged. Run from a
clean checkout in a trusted, isolated Linux x86-64 GNU builder with Python
3.12+, the repository's Rust toolchain and its matching LLVM tools. Allow
loopback TCP and enough disk for two clean release builds plus a linker archive.
Pin Rust and the system image when comparing builds. Training counts depend on
scheduling, so compare the resulting binary's SHA-256, not just the source tree.

```sh
rustup component add llvm-tools-preview
python3 -B tools/pgo/release.py
```

* The native path builds the locked server with the normal feature set and
  the legacy layout script disabled. It runs isolated Memory, Write and Sync servers on
  ephemeral loopback ports. No external database or production data is used.
* The repeated pipeline mix has weight 16. Startup, compact and promoted
  collection lifecycles, and a light sweep of data commands have weight 1 each. Short Write and Sync pipelines each use
  weight 1 and private temporary directories.
  The sweep selects roots from the command catalog, reuses RESP fixtures
  and fills gaps with small valid sequences. It skips blocking operations,
  replication and administrative workloads. Check the printed coverage and
  missing roots when changing the catalog. This is training, not a test oracle.
* P1 uses merged LLVM profiles and linker call graph sorting. Pass
  `--p1` to stop there. P2 uses the highest instrumented block count as a
  frequency estimate, places hot paths first, groups startup and common data
  paths before journal paths and the extended sweep, and leaves unobserved functions unordered.
  It replays the current LLD inputs and checks the address order of all
  selected distinct symbols. No symbol file is needed in the checkout.
* Missing llvm-nm, failed linker capture or failed order verification falls
  back to P1 with diagnostics. Both paths run the data sweep on the final
  executable before replacing `target/official/nazo-state-server`.
  Temporary profiles, link inputs and symbol names are discarded on exit.
  A failed run may leave an older official binary. Check the exit code and
  output path before packaging. Strip a copy if desired.
* For cross builds use `--target TRIPLE` or `CARGO_BUILD_TARGET`.
  Cross builds, unsupported hosts, custom linker or flag environment overrides
  and missing rust-lld or llvm-profdata use regular Cargo output instead.
  Do not package a stale file from target/official on this path. Use a clean
  Cargo configuration without hidden target or linker overrides.
