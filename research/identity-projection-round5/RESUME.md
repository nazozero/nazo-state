# Recovery checkpoint R4: completed fifth-round evidence and open research boundary

Branch: `research/34-identity-projection-round5`.
Issue: https://github.com/nazozero/nazo-state/issues/34.
Read `REPORT.zh_CN.md` first, then the specific proof or result referenced there.
All changes are confined to `research/identity-projection-round5/`.
No main merge has occurred; production and other researchers' branches are untouched.

## Exact frozen source chain

| Stage | Commit | Purpose |
|---|---|---|
| Parent #34 fourth round | `1778a60935b851e463d02cc05b3a7b50d20b8fd3` | Complete inherited checkpoint |
| R0 | `2e715b3b5c61f0b9cef834761826bb3f6015c6fa` | Hypotheses and frozen published inputs |
| R1 | `1f792de485078c8c6d20e5fbab398bb5e1830ddf` | Joint projection, first complete native map and P lemma |
| R2 | `eebc84266b024631b0f0bb3d098c53e8f38a846f` | Native pointer quartet and same-layout explicit bit |
| R3 | `e3044069ffa13af9d0ee42740cb25db460f3d146` | Compiled controller, common migration correction and local three-bit fixtures |
| R4 | The commit containing this file | Completed results, theory corrections, reviews and Chinese report |

`FROZEN_INPUTS.json` contains #26/#28/#32/#33/main exact SHAs. Import only
published fixed results from other researchers, never their uncommitted work.

## Completed work

- Seven complete sequential modes with stable native objects, arbitrary Hash/Eq
  keys, exact collisions, growth/shrink/refinement and sustained deletion/reinsert.
  Rust 1.100.0, Edition 2024. Sixteen library tests, 168,000 differential
  operations, strict all-target Clippy and fmt pass at R3.
- Header sufficiency, minimum local augmenting moves, Hall obstruction/deficiency,
  future-route/refinement budget, unique native-address bridge to #26, all-occupancy
  permutation capacity and exact grouped boundary moves have proofs/oracles.
- Forty-bit grouped counts supply class intervals, main exclusion, move boundaries
  and future classes. Grouped quotient/SIMD interval architecture is prior art;
  the stronger <=32-bit unary occupancy control is documented, not timed.
- Adaptive P validated-cover lemma and commit-word coverage necessary condition
  are conditional proofs. Native concurrency/reclamation/multiwriter publication
  are not implemented. Raw count ABA and incoherent movement prefixes remain.

## Accepted experimental evidence

| Campaign | Fixed source | Timing rows | Separate census rows |
|---|---|---:|---:|
| c1-native-small/large/long | R1 | 1,200 | 150 |
| c2-native-split | R2 | 864 | 162 |
| c3-native-compiled | R3 | 450 | 90 |
| c3-local-three-bit | R3 | 72 local CSV rows | Independent native/oracle receipt |

Every directory contains all rounds, source/binary/data hashes, compiler,
commands, order checks and unit definitions. The complete-map total is 2,514
rows plus 402 census rows; keep the 72 local rows separate. All runs completed;
no benchmark or background experiment is left running.

The main negative evidence must survive recovery:

1. C1 avoids 291,907 logical migration-native reads at n=262,144 but loses
   complete growth and post-growth negative-query time as filter bits expire.
2. C2 implicit and explicit first bits save the same main native reads, but
   the naive implicit controller is expensive. Actual R2 ELF contained stack
   copies and a 312-byte staging memcpy; R3 fixes the common source pattern.
3. C3 confirms the compiled controller helps its predecessor but still loses
   complete build/churn to the same-layout explicit control and lean Swiss.
   Query-candidate counts after split are identical across the four tile controls.
4. Three-bit permutation capacity does not give cheap updates. The current
   canonical constructor is slow; grouped40 fits the same four lines. These
   are constructor counterexamples, not a lower bound against every implicit family.

No physical exclusivity, PMU counts, per-request tail latency or overall new
performance frontier is established. Shared-guest wall time remains exploratory;
Issue #35 is the separate formal-hardware admission gate.

## Corrections and review

R4 adds the finite-width eager condition `b+t<=w` (general width min(t,w-b))
and requires an unused bit for the exhausted-window indistinguishability pair.
The pointer/grouped schedules explicitly require their indicated full hash bits.
The role descriptor has 14 idealized total discrimination bits, not only its
12 dedicated bits. A full pointer-mode remove with spill promotion may perform
four survivor transfers, not just the local quartet bound of two. Independent
allocator addresses can change actual move traces even when controller policy
is exactly equivalent. Grouped prior art and the local class-retagging contract
are explicit. Historical source-bound artifacts remain unchanged.

Reviews are in `review/`. Some reviewers authored parts of the implementation;
authorship is disclosed. These are internal cross-checks, not a substitute for
external independent review or permission to merge main.

## Reproduction without rewriting historical results

Use a fresh detached checkout of the desired frozen source. The runners bind
HEAD and every participating file and refuse to overwrite a named campaign.
For R3, the complete commands from the repository root are:

```
python3 research/identity-projection-round5/measurement/runner.py --name c3-native-compiled --source e3044069ffa13af9d0ee42740cb25db460f3d146 --suite compiled --controls compiled --target native --cpu 0
python3 research/identity-projection-round5/measurement/run_local.py --source e3044069ffa13af9d0ee42740cb25db460f3d146 --cpu 0
```

Run them serially after correctness gates, with no concurrent builds/tests.
Do not run these commands against an R4 HEAD and pretend it is R3. Do not
compare new controller timings with old-source controls as one causal trial.

## Next substantive research step

Do not repeat the exhausted one-bit prototype as a new architecture. A useful
next hypothesis must identify a concrete eliminated memory dependency, executed
computation or publication/coherence obligation. Search for a closed physical
family whose route/move decode reuses observations already necessary for exact
query, rather than appending pointer ranks or a maintained Locator. Include
capacity transitions and protected native publication in the family contract.

Start with an exact small-family certificate/counterexample, then a minimal
Rust implementation, then the same-layout explicit/unary controls and optimized
native Swiss controls. Preserve full initialization, collision, churn, resize,
negative-query and dependent-value paths. The current grouped family is a
strong control with established antecedents, not the next originality claim.
A new general algorithm, cheap exact overflow exclusion, native concurrent
lifetime, multiwriter publication, overlapping resize, TTL and persistence
remain unresolved. Continue on the independent branch; do not merge main.
