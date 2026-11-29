# Resume checkpoint C1 — integrated source before first measurement

Issue #37; branch `research/round5-integrated-state`; baseline `306d40a`.

The fixed joint routing/minimum-deadline witness pair now runs in a complete
guarded arbitrary ordered-key map, with native ownership, exact TTL, TTL-only
renewal, positive location hints and atomic declared-key transactions. Optional
persistence reuses baseline checksummed framing/sync and adds payload-origin
replay. No complete-engine advantage is claimed and no accepted timing exists.

Before C1: Rust fmt and all-feature/all-target strict Clippy pass; 27 unit tests
plus seven independent integration tests pass. One ignored journal subprocess
entrypoint is invoked by its passing crash-test parent. Local representation
checks cover 8,844 legal states / 355,476 requests and 20,000 history steps.
The independent integration suite includes 30,000 differential operations,
paused native borrows, callback panic, exact collision, growth and concurrent
transactions. External byte smoke: 18 cases/2,304 operations, no errors and
matching checksums; timings discarded. Further durable wrapper audit is active.

Next: run the first serialized, source-bound physical discriminator, including
the strong route-only/cached-min control and Baseline/Kevy/Valkey byte tiers.
Current min repair deliberately scans conservatively; preserve C1 as evidence,
then derive invalidation-aware repair for BOTH candidate and cached control.
The one-witness alternative is a new hypothesis, not yet implementation/evidence.
Review P/Q/I remote heads between stages. #35 remains physically blocked; software
CPU clocks and RSS/PSS work, hardware PMU probes return ENOENT.

Only root commits/pushes. Worker files are owned separately; no main merge.
Toolchain `/home/agent/.cargo/bin`, Rust +1.100.0. The existing dependency cache is
at `/workspace/scratch/f24e11454917/toolchain/cargo` (set task CARGO_HOME only).
