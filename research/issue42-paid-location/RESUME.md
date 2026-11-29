# Resume: C1 complete, C2 direct-native and grouped-Swiss controls in preparation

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

C1 source `4a1eaea9987341888b497be5aafbee671c5c1381` completed all 210 throughput
and 75 separate latency rows, with every observation retained. The tail phase
has 100,000 observations/run at 65,536 keys. Both phase verification receipts
confirm unchanged source/ELF. Independent checks reproduce all exact read-only
traces and output checksums, 95 configurations and 1,075 aggregate metric groups.
There is no C1 timing process left. Do not replay C1 or inherited C1–C5.

User objective correction and resulting C2 selection are in DECISIONS.md.
Next: finish exact/native grouped-Swiss tests and non-author review; freeze the
new C2 native/byte/census source, inspect each actual ELF, then execute the newly
declared cases. A general source-envelope propagation scheme is not required.

Toolchain: `/home/agent/.cargo/bin/cargo +1.100.0`.
Available dependency cache from inherited runs:
`/workspace/scratch/f24e11454917/toolchain/cargo`.

Fixed inherited P/Q/I inputs and the contract are in README.md. Refresh remote
Issue comments before finalizing conclusions; do not adopt unpublished work or
alter another researcher's branch.
