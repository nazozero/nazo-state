# Reproducing the final factors

The production source and hosted invocation are at 1d0cd263f90f528ff40566f57bd6ced49fa4515a. The hosted CSVs in this directory reproduce the measurements printed by run 47990252238. Each row is a window. Use medians across rounds of the same case and arm. Run on Rust 1.100 with the released server, Python 3 and a local filesystem. The general TCP oracle accepts two server executable paths, first #145 then the candidate.

For the size gate factor, start with two disposable copies of 1d0cd263. In one remove just the early-return size check in Operation::deadline_only. In both add the following hooks at the end of src/durable.rs solely for the example, copy small_factor.rs to examples/small_factor.rs, and build with `cargo build --release --locked --features fixed-clock --example small_factor`. Run `python3 small_factor.py ALL_RENEW_ELF SIZE_GATE_ELF EMPTY_DISK_DIR OUT.csv`. This exercises the real writer, directly observes the emitted tag and compares recovered row contents against the original bytes.

```rust
impl PersistentStore<false> {
    pub fn research_open_at(dir: &Path, wall: SystemTime) -> io::Result<Self> {
        Self::open_at::<false>(dir, 64, wall, Instant::now(), false, None)
    }
    pub fn research_entry_bytes() -> usize { recovery::RENEW_BASE_BYTES }
}
```

For the join-clock cases, run `python3 join/buildtrial.py OLD_TREE FINAL_TREE TARGET_DIR OUTPUT_DIR ARM` with absolute paths. For arm `old` use 63782ca3, for `historical` use 7a78b49c, and for `final` use 1d0cd263. The stale-epoch test explicitly injects an old observation. The independent hardware litmus is checkpoint-clock146.c. Run join/finaltcp.py with the frozen tcp_checkpoint.py from commit 38142bf0 under research/full-path-after-143, the historical and final instrumented servers, an output directory and a local scratch directory.

For the rejected decimal factor, copy tcp_controls.rs from that same frozen checkout to decimal/oldclient.rs before running decimal/panel.py and decimal/repeat.py. For the exact randomized recovery check, copy independent_history.rs next to src/durable.rs under src/durable/, register it with `#[cfg(all(test, feature = "fixed-clock"))] mod independent_history;`, then run `cargo test --features fixed-clock --lib durable::independent_history -- --nocapture`.
