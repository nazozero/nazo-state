# Resume: C1 and C2 native complete; byte/lifetime controls in progress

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

User objective correction and resulting selections are in DECISIONS.md.
The highest goal is minimum necessary cost and best real performance; originality
is optional. Do not preserve constructions to maintain theory or prior work.

C2 engine/native/external source is frozen at `a3afa0c9bb227fd829f8ea0b6c16d76f01847163`.
Direct-native and grouped Swiss passed debug/release semantic gates and separate
non-author reviews. Native 294 throughput + 147 tail rows are complete, with
independent exact trace/final-state replay and arithmetic review. Their evidence
is published at `5cca9ea0ed6de17f864234d677df1f22a19a9ef2`.
Native actual ELF: `be914efa3aec810ff274908a0534b8a6360e209082222fa1c57e0d9527f67857`.
External actual ELF: `34da3b93748e4e245a610287ed2c660de4e537880b6bcf6be17e2f2f2d333d9b`.
Both actual linked paths have inspected codegen receipts.

Next: finish already declared external 288 throughput/288 tail rows, plain75 /
counted25 native-lifetime census, and the new unchanged-Baseline shard study.
Never restart a nonempty campaign directory; inspect its completion receipt or
retained failure first. Do not replay C1/#37. A general source-envelope
propagation scheme remains unimplemented and is not required.

Toolchain: `/home/agent/.cargo/bin/cargo +1.100.0`.
Available dependency cache from inherited runs:
`/workspace/scratch/f24e11454917/toolchain/cargo`.

Fixed inherited P/Q/I inputs and the contract are in README.md. Refresh remote
Issue comments before finalizing conclusions; do not adopt unpublished work or
alter another researcher's branch.
