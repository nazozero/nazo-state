# #42: minimum necessary state-access and persistence costs

Date: 2026-12-01 (Asia/Shanghai). Research branch; production baseline remains
`af3f425c13d345e168eddb91dec60ee53baee237`. No main merge.

## Inherited, without repeating historical experiments

- #33 P2: fair successful durable unlock improves starvation tails but raises
  CPU and reduces throughput. Ordinary Store already uses a static unfair path;
  historical ordinary regressions are unresolved, not proof of added fair work.
- #49 / #66 / draft #68 S4: two independent complete-frame logs retain strong
  durability, but batching and readiness tradeoffs did not pass adoption gates.
  Ordinary Store source is unchanged from the baseline.
- #67 / draft #69 A2: Accepted/Write/synced receipt and EachBatch/OnBarrier are
  separate contracts. Large Write gains do not establish equivalent Sync gains.
  Ordinary Store source is unchanged; adverse tail and memory gates remain.
- #64: fixed ordinary-read, full-engine and competitor evidence remains valid
  with its original source, measurement and hardware qualifications.

## Concrete new questions, frozen before measurements

1. Same executable, cloned real RandomState, identical insertion and trace,
   persistent worker threads, fixed work and ABBA/BAAB plus A/A controls.
   Is there reproducible ordinary-memory work attributable to P2? A2/S4's
   byte-identical Store sources must not be portrayed as a new runtime mode.
2. No-expiration durable Put/Delete unnecessarily call SystemTime::now and
   Instant::now. Can lazy per-operation/per-transaction deadline conversion
   remove those calls with identical encoded semantics and no Store changes?
3. Strong durability requires writer exclusion and stable observations across
   I/O, but not necessarily reader exclusion. An upgradable-read reservation is
   only a research hypothesis. Exact TTL can make a pre-expiry observation and
   a concurrent post-expiry read impossible to linearize. This counterexample
   must be resolved or the candidate rejected before claiming correctness.

## Gates

- Rust exactly 1.100.0, Edition 2024; forbid unsafe in the library.
- No replacement of safety hashing, complete equality, native ownership,
  FnOnce, transaction atomicity, TTL or the selected persistence guarantee.
- Deterministic semantic controls precede timings. No physical power-loss claim.
- Measure only a finite new mechanism control, with every negative retained.
  Do not rerun previous P2/S4/A2 or #64 matrices.
- Root serializes timed experiments. Parallel agents may read, implement and
  compile before timing starts. Hardware isolation and PMU remain unknown until
  observed; no missing counters are inferred.
- Do not promote a local improvement without full-path throughput, CPU, memory
  and qualified tail evidence. Baseline stays production in the meantime.

## Recovery

Main checkout: `/workspace/scratch/47458dd4d978/nazo-state`.
Isolated candidate worktrees: `../lazy-deadline`, `../reader-prototype`.
Toolchain: `/workspace/scratch/f24e11454917/toolchain/rustup/toolchains/1.100.0-x86_64-unknown-linux-gnu/bin`.
Cargo cache: `/workspace/scratch/f24e11454917/toolchain/cargo`.
Do not load binary archives, Base64 or raw large logs into model context.
New results and exact source/ELF identities will be appended to this checkpoint.
