# Fifth-round integrated state research

Research [#37](https://github.com/nazozero/nazo-state/issues/37), draft review
[#41](https://github.com/nazozero/nazo-state/pull/41), continuation
[#42](https://github.com/nazozero/nazo-state/issues/42).
Independent branch: research/round5-integrated-state.
Production baseline: 306d40af3cbf2fa591ddc7735064078ce2000903. No main merge.

## Outcome

[Complete Chinese research report](REPORT.zh_CN.md) records five alternating
construction/proof/implementation/measurement checkpoints and **1,347 retained
per-run timing aggregates**. Two complete research crates implement exact native
state, non-Clone values, scoped borrowing, owned removal, TTL, declared-key
FnOnce atomic transactions and optional synchronous WAL recovery.

C1–C3's shared route/minimum witness families close mathematically but do not
produce a broad performance win. C4 replaces an exact minimum obligation with
a conservative observation certificate, while keeping exact native state.
Matched eager/lazy and inline/side controls isolate maintenance timing from
scan density. At 65,536 keys, C4 side gates improve a complete sparse-expiry
cycle from Baseline27.913us to 1.976/2.080us in this guest.

C5 preserves the same directory/gates and moves native ownership into guarded
sparse slots. Vacant slots hold their own free chain, and validated positive
current-key coordinates can bypass the directory. Prepared side-mode medians
improve from boxed43.696ns to arena28.066ns; the complete path also changes
40B/48B handle footprint and includes cold first resolutions. Ordinary fresh-key
access, churn and the external byte screen establish no general superiority
over Baseline/Kevy. Large-inline movement and high-water retention are unmeasured.

**The requested broad equal-semantics performance goal is not achieved.**
Valkey includes its TCP/server path; native closures, owned returns and recovery
cannot inherit an algorithmic speedup claim from byte GET/SET. No global
originality claim follows from a correct local construction or a scoped result.

| Checkpoint | Retained per-run aggregates |
|---|---:|
| C1 | 129 |
| C2 | 96 |
| C3 | 180 |
| C4 | 522 |
| C5 | 420 |
| Total | **1,347** |

## Theory and implementation

- [CERTIFICATE_REPAIR](theory/CERTIFICATE_REPAIR.md): the common-command
  intersection criterion connects exact future-cache repair, representation
  fibers and conservative observations. Existence does not give a cheap finder.
- [OBSERVATION_GATES](theory/OBSERVATION_GATES.md): strict-skip correctness,
  monotone clipped time encoding and the restricted false-scan charging theorem.
- [ARENA_LOCATORS](theory/ARENA_LOCATORS.md): guarded movement, slot/directory
  bijection, embedded vacancies and current-key hint validation.
- [RELOCATION_GATES](theory/RELOCATION_GATES.md): independently reviewed
  incoming-only conservative update under known physical relocation. Its
  direct-native-table application is unimplemented and is not a novelty claim.
- prototype/: safe Rust1.100.0 / Edition2024 boxed engine and complete tests.
- arena/: separate safe Rust1.100.0 / Edition2024 movable-owner engine.

Region guards are the explicit publication and lifetime authority. P's collector
is not layered inside them and credited again. Physical coordinates, key-scoped
WAL origins, durable decisions and borrow authority remain distinct. Latest P
94f5288, Qb2d44bb and If069b7c3 are absorbed with their current premises.

## Evidence and recovery

C5 measured source is a1d8df5bbb353763d6b5a298525d4c63bb06053f.
The containing final evidence commit adds no measured-source change. Full source
validation has 57 boxed and42 arena tests per debug/release suite, including
inherited/adapted tests. Both exact-toolchain research CI and inherited CI passed
at the measured source. Independent proof/contract and external numerical reviews
are in audit/; all source/actual-ELF bindings and retained ranges are in hardware/.

- [SOURCE_SNAPSHOT.json](SOURCE_SNAPSHOT.json): pinned inputs and final refresh.
- [CONTRACT.md](CONTRACT.md): actual native and persistence semantics.
- [FEEDBACK.md](FEEDBACK.md): hypotheses, counterexamples and measured reversals.
- [RESUME.md](RESUME.md): frozen sources, evidence boundaries and next action.

All timing is exploratory until #35's physical-resource and hardware-PMU
admission is satisfied. Unavailable counters remain null with actual errors.
No timing/build job remains running at this checkpoint.
