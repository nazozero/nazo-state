# C: ordinary TCP execution, 2026-12-12

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Frozen PR baseline: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- Branch: `research/pr158-session-c-execution-20261212`; A integrates into #158.
- Prior C study: `a5f2d4a`; prior C results: `5f7d3e3c`.
- Current work: independent direct-native effects-collector candidate. Only
  `Connection::step_with_session` changes: Engine keeps its existing collector;
  Session/control/transaction dispatch keeps the outer collector. No acceptance
  or performance result yet. Shared boundary registered in #158 comment
  [7639759825](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7639759825).

## Inherited decisions

- Adopted before this session: `8d419fc8` grouped Args directory and `756b20a6`
  Args accessors; both are already ancestors of e08.
- TCP26 consuming-Vec `3207c15d -> bd9a93a`: **HOLD**, no repeat. Run
  [48825438472](https://github.com/nazozero/nazo-state/actions/runs/48825438472),
  artifact `16547533122`, SHA256
  `cda1e70792d842aae974f2be0dd75c27ca291ea70c5ad46f35a5d527f9dd1d30`;
  final decision [7628833839](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7628833839).
- Header/tracking/SmallVec/framing/spans remain their previous HOLD decisions;
  none was silently added to e08.
- Admission R3 `d504efec -> dff1b5af`: **HOLD**, no repeat. Existing paired
  SET/mixed counterexamples and review at `e3827e2`, run `48896545343`.
- DirectDispatch/Probe `f0e607e9` and Stats owner `cff134ef` belong to A's existing
  studies. Do not reimplement or rerun them as new C work. Run `48845285324`
  owner-reuse jobs completed build/correctness; their failure status reflects
  incomplete AA/tail gates, not a compiler failure.
- Default ordinary TCP regression evidence: main -> `7b434a55`, run
  [48827667082](https://github.com/nazozero/nazo-state/actions/runs/48827667082).
  Do not relabel those measurements as an e08 rerun.

## Execution and evidence

- Native Git and Rust 1.100.0 are available in the shared execution environment.
  C directory is `/workspace/scratch/96bf9c3c9758/nazo-state-c`.
- Shared heavy lock: `/workspace/scratch/nazo-state-pr158-heavy.lock`, observed
  inode `265119`; never unlink/recreate it. No C performance load has run.
- A's exact e08 default build was SIGKILLed before a service ELF existed; see
  [7639589370](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7639589370).
  Do not repeat that build locally or substitute reduced CGU/profile. Use an
  isolated Actions runner for default release build and measurement.
- e08 PR Engine `48845239833` includes a cancelled macOS job; Redis
  `48845239838` succeeded. No claim that current head is all-green.
- Existing raw artifacts remain at their existing URLs. They are not copied,
  downloaded, repackaged or recomputed by this continuation.

## Next

1. Review the independent effects candidate for active replication, expired
   predecessors, partial failures, unwind and nested Lua/EXEC boundaries.
2. Reuse existing relevant correctness oracles; add only missing semantic cases.
3. Freeze exact parent/candidate and run default full-feature TCP GET/SET/MGET,
   P1/P16 and mixed workload comparisons with AA and balanced AB, server/client
   CPU, P99 and memory. Retain all negative and inconclusive cells.
4. Keep MGET's erased read callback bridge as a separate, unimplemented fallback;
   do not combine it with the effects candidate.
