# Frozen first-round evidence and consequences

This second round may read first-round findings. The four commits below were fetched by exact SHA, never by a moving second-round branch. Only metadata titles of later issues were visible; no other second-round issue body or candidate was read.

| Track | Frozen commit | Inspected findings and failure records | Consequence for this round |
|---|---|---|---|
| Concurrency, #2 | `176f2823da04b5c55d5f4d38bcc2077657a9303b` | `research/concurrency/theory.md` (model/constraints/counterexamples), `kernel-review.md` (SC proof and AR IRIW rejection), issue phase decision | Invisible read and multi-location publication need separate proofs. Per-location acquire/release cannot establish an arbitrary global snapshot. A fixed scalar result is not native borrowed-value lifetime support. |
| Layout, #3 | `5fc11dd75f7d51daad150d85bee7c238cb87e671` | `research/data-layout/README.md`, issue checkpoint/evidence index | Dependent reads and independent throughput can rank oppositely. Origin/movement proofs have a strict region model. History-dependent retained capacity must be charged. Existing quotienting/grouping/rank is not newly original. |
| Independent model, #4 | `077272bbb76d34bf13019087d81b9240439d0a9b` | `research/independent-state-model/HORIZON_LIMIT.md`, cost-budget sections and issue experiment decision | An old-horizon count has a precise indistinguishability obstruction; a retained exact minimum is a counterexample to a generic small-summary empty-query lower bound. Maintenance must be charged jointly. |
| Space-time, #5 | `9353124e2b9ad346e434d823a42eb5c6b073d64f` | `research/spacetime/model.md` (model/failure examples), `factorization.md`, issue experiment decision | Independent cuts do not become one scalar prefix. Equal current TTLs do not imply shared future updates. A stale scalar repaired by CAS can lose a lowering update; data and certificate consistency need proof. |

## Failures to preserve, not repeat

1. **Stronger controls reverse a headline.** The first-round concurrent scalar study rejects a broad lock-replacement win when compared with one lock per pair. Its restricted pure-hot-read lead does not establish general throughput or lifetime behavior.
2. **Reduced inspection can lose total time.** The independent expiry coverage scheme loses 32/33 first-matrix cells and all three stronger-control confirmation comparisons. These are inherited first-round observations, not measurements rerun here.
3. **Logical state does not determine physical space.** Layout rotation histories retain different overflow/capacity for identical final maps; fresh-fill memory measurements alone are insufficient.
4. **A summary can trade writes for reconstruction.** Renewing an earliest deadline can cause repeated scans with zero deletions. Any new coded hint that delays updates must charge stale-hint correction and final drain.
5. **An exact value can still be an invalid snapshot.** The source IRIW and mixed-publication counterexamples prohibit treating per-cell atomicity as multi-cell consistency.

The original sources and compact data remain in their frozen commits. This file neither duplicates their large matrices nor accepts their reported hardware windows as the exclusive-host evidence required by this second round.

## Baseline observed again in this session

The baseline source is `306d40af3cbf2fa591ddc7735064078ce2000903`. `Cargo.toml` declares Edition 2024 and rust-version 1.95. It was built without source modification using exact official Rust 1.100.0 (`0ef1bc386059596dada8fb65b50425aab2ea637a`, LLVM 23.1.5).

`cargo +1.100.0 test --all-features --locked` passed 43 runtime tests plus 2 doctests. Three ignored entries are subprocess entry points used by parent crash tests. The checks cover native values, collisions, prepared reads, exact expiry, callback staging, concurrent histories and durable recovery; they do not prove every execution or power-loss behavior. Existing test results are recorded as regression evidence, not as a novel research outcome.
