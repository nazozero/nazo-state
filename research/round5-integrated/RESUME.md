# Resume checkpoint C2 — first measurements retained, selective repair frozen

Issue #37; branch `research/round5-integrated-state`; baseline `306d40a`.

C1 engine source `ab9e82515015ee72a8666e3de815ec739bd75397`; internal runner
`d386cc4e1c3e10f3c5dc1ff1e0e9d17c93b6021a`. All 84 internal and 45 external
rows, source/binary bindings and essential summaries are retained. Independent
review checked arithmetic, checksums, source hashes and actual-loop instruction
bindings. `FEEDBACK.md` records the negative complete-path result: shared pair
alone did not beat Baseline on any internal workload median, and same-layout
cached minima improve sparse expiry. No global engine advantage is claimed.

C2 implements invalidation-aware repair in BOTH the implicit pair and explicit
cached-minimum controls. It removes redundant sweep minimum reads. The external
Baseline adapter is now monomorphic; final external work must identify this
benchmark change and cannot use C1 absolute timing as an algorithm attribution.
Current core: fmt, strict all-target/all-feature Clippy and 40 tests pass (28 unit,
5 durable, 7 independent semantic); ignored crash-child entrypoint is invoked by
its passing parent. Full native borrow/ownership, TTL, callback-once transactions
and real-file recovery paths are exercised. Durable I/O still lacks device/power
loss admission and no complete persistent-performance win is claimed.

Immediate next action: serialize source-bound C2 internal renewal/transaction/
sparse-expiry measurements at 4,096 and 65,536 keys, three repetitions, using
`hardware/internal_matrix.py`. Then integrate the staged single-minimum family
and a strong ordinary packed-selector control, verify native closure/collisions,
and measure the exact dependent-load/movement tradeoff. Scratch draft is not a
fixed checkpoint and must be tested before any performance claim.

Review P/Q/I remote heads between stages. #35 remains physically blocked:
software CPU clocks and RSS/PSS work; hardware PMU probes return ENOENT and
exclusive physical resources are not established. C1 external process-tree
sampling did not include all known children and short phases have coarse CPU
ticks; use only the explicitly scoped endpoint observations. Never impute peaks.

Only root commits/pushes. Worker files are owned separately. No main merge;
independent review and draft PR remain gates. Rust toolchain is 1.100.0,
Edition 2024; toolchain path `/home/agent/.cargo/bin`. Dependency cache is
`/workspace/scratch/f24e11454917/toolchain/cargo` (task CARGO_HOME only).
