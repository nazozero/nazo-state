# #42 finite guard storage — source checkpoint

Parent research evidence: 72ad24732422f5c180f4133f5d61220ea9541e38.
Production reference: af3f425c13d345e168eddb91dec60ee53baee237.
The engine and acceptance source at the parent match this reference.

One independent candidate replaces the transaction's guard Vec with two inline slots, retaining capacity N for larger arities. The direct smallvec dependency was already locked transitively. This branch contains experimental engine source. The code still obtains the original sorted locks, uses the same observation time, and executes the original callback and before-publish hook. No adoption decision is made at this checkpoint.

Planned measurements: count allocations on deterministic native inputs and in the actual public acceptance executable, check same-process model controls, then run paired public throughput/latency with ordinary operations and official tx2 references. Each tail population must pass its original sample gate. Retain counterexamples, fallbacks and the implications for large N and deletions.

## First measured checkpoint

Source checkpoint cd2a4fef84d331b29ee299ef1dbe50933e780de3 has complete tree 8dae422435df9d78adf7c20030291b81e86b2c8e. The real executable and deterministic all-size allocation controls both confirm the guard allocation disappears for N=2. The first 5-round public gate rejected generic inline slots. See PUBLIC.md, allocation/, component/, MECHANISM.zh_CN.md and the independent error-only patch under rejection/. Source and binaries used for these experiments remain separate from the original production reference. A second independent two-key direct mapping is recorded as a patch against af3 in scalar/guards.patch.
