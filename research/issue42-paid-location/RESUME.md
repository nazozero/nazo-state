# Resume: C1 source controls ready for same-build measurements

Branch: `research/issue42-paid-location`, parent `1913b57` (#37 C5).
Issue: #42. No main merge. All old timing evidence remains unchanged.

Implemented:
- Symmetric `read_direct`, `prepare_narrow_read` and guarded narrow reads in
  the Box/arena crates. Old paths remain callable. Actual u64 handles are 32B
  each; old handles are 48B Box/40B arena. Non-Clone/!Unpin guard tests pass.
- Same-build C1 harness and fixed matrix under `hardware/controls` and
  `hardware/matrix.py`. Actual optimized ELF retains prepare-builder calls in
  both old ordinary paths and removes them from both new direct paths.
- Independent foundations and finite source-envelope checker. The envelope
  alternative is unimplemented; the exact incoming direct control is separate.
- Direct-native implementation and review proceed in a separate new crate;
  it is not compiled into C1 and does not change C1 measurements.

No new timing process has started at this source checkpoint. Next execute the
declared 210-row C1 throughput phase and 75-row separate latency phase, preserving
all rows. The latter uses 100,000 operations per run at 65,536 keys. Each phase
records its exact Git source and actual ELF. Do not replay inherited C1–C5.

Toolchain: `/home/agent/.cargo/bin/cargo +1.100.0`.
Available dependency cache from inherited runs:
`/workspace/scratch/f24e11454917/toolchain/cargo`.

Fixed inherited P/Q/I inputs and the contract are in README.md. Refresh remote
Issue comments before finalizing conclusions; do not adopt unpublished work or
alter another researcher's branch.
