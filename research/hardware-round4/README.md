# Round 4: original algorithms under physical costs

Tracking: [Issue #32](https://github.com/nazozero/nazo-state/issues/32).
Independent branch: `research/round4-hardware-support-issue32`, based on
`306d40af3cbf2fa591ddc7735064078ce2000903`.

This investigation alternates exact mathematical work, executable prototypes,
hardware discrimination and revised theory. A restricted new construction may be
valuable while slower than a mature control. Neither a smaller abstract count nor
a noisy timing result establishes an engine speedup.

## Current checkpoint

Initial source/contract checkpoint. The pinned predecessor inventory is in
`SOURCE_SNAPSHOT.json`. The independent audit, proofs and reproducible kernels
are being developed under this directory only. No changes to other research
branches or the production engine are included.

Rust is exactly **1.100.0**, Edition **2024**. The standalone harness has no crate
dependencies and does not inherit the baseline package's historical MSRV.

```sh
cargo +1.100.0 test --manifest-path research/hardware-round4/harness/Cargo.toml --offline
cargo +1.100.0 build --manifest-path research/hardware-round4/harness/Cargo.toml --release --offline
research/hardware-round4/harness/target/release/bench --list
```

## Acceptance stages

1. Scoped mathematical statements and independently checked finite witnesses.
2. Correct executable prototypes with exact identities and native value ownership.
3. Source-bound exploratory measurements with explicit unavailable metrics.
4. Physically isolated, counter-supported measurements on a verified host.
5. A complete engine comparison with equivalent semantics, including reclamation,
   TTL, callbacks, transactions and persistence when claimed.

The current executor cannot pass stage 4: physical exclusivity and topology are
unverified and `perf_event_open` for cycles returned ENOENT. Binding to a visible
logical CPU succeeds but does not prove physical isolation. CPU cycles,
instructions, cache misses, branch misses and coherence traffic remain unavailable;
wall-clock nanoseconds are not converted to any of those metrics.

`EXPERIMENTS.md` is the shared experiment contract. Keep binaries, raw latency
samples and bulky profiling outputs in ignored `work/` or `harness/target/`.
Retain only compact aggregate rows, verification receipts, provenance and exact
reproduction commands.

