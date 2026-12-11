# Independent on-demand resource evidence audit

**Status: incomplete_or_failed**

Candidate: `e97b5a09177f3f16ac79c3224478cb348a143eb2`; tree: `711a7a9c11ed3c2fd2eed89c042c85150c47f31f`.

Checks performed: 54; findings: 6.

This audit reads raw evidence and native Git objects. It does not run the product or either retained ELF.

## Findings

- producer did not complete the declared gate
- unexpected command failure/timeout: normal-build
- Git clean evidence absent: source-clean-restored
- source manifest check absent: source-manifest-restored
- source manifest check absent: source-manifest-after
- audit could not complete: ValueError('actual product compilation did not produce a normal test ELF; no unexecuted gates count as passed')

Actual positive commands: 0; actual negative commands: 0.

- Compiler normal: `E0499` — cannot borrow `factory` as mutable more than once at a time.

## Boundaries

- No throughput, latency, or memory improvement is established by these correctness tests.
- The check/spawn shared-mutex order is a source argument. The test does not observe every concurrent shutdown interleaving.
- Raw runtime rlibs are not retained by this artifact; their producer hashes are not relabeled as independently recomputed bytes. Cargo identity and fresh reuse are checked separately.
