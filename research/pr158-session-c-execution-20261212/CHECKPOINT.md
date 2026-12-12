# C: ordinary TCP execution, 2026-12-12

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- Frozen PR baseline: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- Branch: `research/pr158-session-c-execution-20261212`; A integrates into #158.
- Prior C study: `a5f2d4a`; prior C results: `5f7d3e3c`.
- Effects product: `d7553f347a775dc0c4da8552094f81f189e6fc17`, parent e08. Only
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

## Current frozen acceptance

- Independent Counter layout product: `dd01a199969b252b028e69e1d91aa69b3b14075d`,
  parent e08, branch `research/pr158-session-c-counter-layout-20261212`.
  Private repr(C), unchanged 288-byte type and atomic/statistics semantics.
  Standalone layout evidence is not a service performance result.
- `plan.json`, `study.py` and branch-only `session-c-execution-study.yml`: one
  isolated runner, baseline built once, independent effects/layout builds with
  original default O3/ThinLTO/debug1/CGU1 and full default feature closure.
- Common `effects_oracle.py`: Memory/Write/Sync x RESP2/3, active PSYNC/WAIT,
  expired predecessors, EXEC/Lua/errors/MONITOR and ACK-before-SIGKILL recovery;
  Write/Sync actual WAL-header EIO controls reuse the original fault fixture.
- 12 ordinary TCP cases, shared four-pair AA and independent four-pair AB,
  3-second windows. Actual reactor CPU/affinity, client capacity, CPU/op,
  whole-batch P99, RSS/PSS and post-window command histograms retained.
- Frozen study SHA: `a0568125dea0ca2e9d80064b4a9425f9f01d5f31`; default
  [run 48907372951](https://github.com/nazozero/nazo-state/actions/runs/48907372951)
  ended at a controller JSON reader error after parent Cargo exit 0 (870s); no
  oracle/performance windows. New fault artifact `16587346572` (72,633 B), SHA256
  `5c539ceb2e1db53b7e2897b1f845d2021bcfbbd6a016cf484e831daf0cbcd401`.
  Only four necessary new small logs were read once by direct tool transfer.
  This is not a product counterexample or a completed performance experiment.
- Ordinary CI [48907372776](https://github.com/nazozero/nazo-state/actions/runs/48907372776):
  job 150413676743 succeeded (source identity, fmt, all-target/all-feature
  clippy, workspace all-feature tests, reduced/persistence tests and acceptance
  controls); minimal capability and replication API-union checks also passed.
  Default capability and release-correctness (including WAL/directory fault
  controls) subsequently passed. Remaining matrix jobs are pending.
- Reader repair accepts Cargo-vv prefixed chatter, strips ANSI and retains all
  actual profile/feature/freshness gates. Two positive and 15 rejection controls
  execute before any build; real complete lines from the new fault also passed.
- The first x86 runner exposed 4 logical/2 physical CPUs. Corrected work uses
  separate ubuntu-24.04 and ubuntu-24.04-arm jobs: explicit SMT sharing where
  necessary, actual reactor/physical-core observations and total client CPU.
  Native architecture results are separate, with no production scheduling edit.
  The completed runner did not preserve an ELF, so its build cannot be reused.
- Independent MGET callback candidate: `5b8d62b06a495fdf238ff95356f24bc67c4725d8`,
  parent e08, `research/pr158-session-c-mget-callback-20261212`; uncompiled and
  unmeasured, not part of the current three-arm run. Do not integrate yet.
- Read-only exclusions: eight ordinary receive/send/buffer functions match
  frozen main byte-for-byte. Normal successful GET/SET/MGET resolve compact
  metadata once, full catalog zero times; no duplicate catalog-cache project.
- D f7ca6758 -> c75287c8 already covers skipping Lua completion polling before
  first Lua use. Inherit its HOLD, no repeat. Outstanding-task counting would
  only extend the previously-used-but-idle case and is not being implemented.

## Next

1. Run the frozen branch workflow; baseline oracle first, then each candidate.
2. Inspect exceptions and retain all AA failures/negative AB. Do not adopt from
   standalone layout, single metric or client-limited throughput.
3. Hold MGET callback until its default code-generation cost is measured;
   do not turn read-only exclusions or old D coverage into new experiments.
4. Send exact adopted/HOLD SHAs and evidence to A; do not merge #158.
