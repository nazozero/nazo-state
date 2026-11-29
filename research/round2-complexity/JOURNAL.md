# Checkpoint journal

## C0 — mandate, frozen baseline and initial environment

2026-11-29. Created Issue #19 and local isolated branch from `306d40af3cbf2fa591ddc7735064078ce2000903`. Read baseline semantic/design records and first-round issue summaries. No other round-two issue body, PR or candidate was read; only issue titles were filtered to identify first-round sources.

Initial probe: `rustc`, `cargo`, `rustup`, `lean`, `lake`, `perf`, `numactl`, `valkey-server` and `redis-server` absent from PATH. `git`, `gh`, `curl` and `taskset` are present. Process CPU affinity is 0–8; `lscpu` fails because `/sys/devices/system/cpu/possible` is absent. `/proc/sys/kernel/perf_event_paranoid` is 2. No exclusive physical-CPU ownership is demonstrated.

Original Rust release source: https://doc.rust-lang.org/releases.html lists version 1.100.0 dated 2026-11-12. Downloads of https://static.rust-lang.org/dist/channel-rust-1.100.0.toml and https://sh.rustup.rs succeeded. Downloading metadata is not compiler validation. Installation is next, after publishing this checkpoint.

Next discriminator: establish an actual exact compiler and accessible measurement environment, read first-round proofs/failures, and verify new mathematical constructions before selecting experiments.

## C1 — first-round failures, exact compiler, hardware admission

The official toolchain now executes as Rust 1.100.0, commit `0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5. The unchanged baseline passed 43 runtime tests and 2 doctests. See `FIRST_ROUND.md` for the frozen first-round reports/proofs read and their consequences; no other second-round candidates were inspected.

Hardware admission failed: physical topology/reservation is not exposed, `lscpu` cannot enumerate its required sysfs data, and a user-only hardware-cycle `perf_event_open` returned -1/errno 2. This is the observed result, not an inferred permission diagnosis. `evidence/environment.json` preserves the probe. No formal hardware benchmark can be claimed on this host. Continue mathematical derivation, safe execution, exact operation counts and clearly labeled exploratory timing; a dedicated verified host remains an external requirement.

Initial shell push failed for absent credentials. The authorized GitHub Git-data connector published content-equivalent checkpoint `60354bba7d865a87e31991e581ca2ae306f295d5`; Issue #19 was corrected to that actual SHA. `PUBLISH.md` is the recovery procedure.

Next discriminator: derive and implement the finite RIR identity from the new GIR/ETH construction, measure explicit dynamic fanout, and test whether compression or lazy maintenance removes cost or only moves it. No whole-engine comparison is admissible until a candidate preserves the complete contract.
