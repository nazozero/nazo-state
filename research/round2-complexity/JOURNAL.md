# Checkpoint journal

## C0 — mandate, frozen baseline and initial environment

2026-11-29. Created Issue #19 and local isolated branch from `306d40af3cbf2fa591ddc7735064078ce2000903`. Read baseline semantic/design records and first-round issue summaries. No other round-two issue body, PR or candidate was read; only issue titles were filtered to identify first-round sources.

Initial probe: `rustc`, `cargo`, `rustup`, `lean`, `lake`, `perf`, `numactl`, `valkey-server` and `redis-server` absent from PATH. `git`, `gh`, `curl` and `taskset` are present. Process CPU affinity is 0–8; `lscpu` fails because `/sys/devices/system/cpu/possible` is absent. `/proc/sys/kernel/perf_event_paranoid` is 2. No exclusive physical-CPU ownership is demonstrated.

Original Rust release source: https://doc.rust-lang.org/releases.html lists version 1.100.0 dated 2026-11-12. Downloads of https://static.rust-lang.org/dist/channel-rust-1.100.0.toml and https://sh.rustup.rs succeeded. Downloading metadata is not compiler validation. Installation is next, after publishing this checkpoint.

Next discriminator: establish an actual exact compiler and accessible measurement environment, read first-round proofs/failures, and verify new mathematical constructions before selecting experiments.
