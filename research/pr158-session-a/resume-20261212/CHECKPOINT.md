# PR #158 — session A continuation

Updated: 2026-12-12 00:35:58 UTC / 08:35:58 Asia/Shanghai.
All work belongs to [PR #158](https://github.com/nazozero/nazo-state/pull/158); do not merge it.

## Frozen integration state

- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- PR head: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`, open/draft/unmerged.
- B/E accepted leaves and G HLL/TopK contributions already in this integration are inherited. Do not restore old specialist trees over it.
- Global default baseline run [48827667082](https://github.com/nazozero/nazo-state/actions/runs/48827667082) measured main → **7b434a55**, not e08. Its TCP4 Write ordinary-operation regressions remain evidence: throughput −39.69%…−45.66%, CPU +43.09%…+67.39%, P99 +58.56%…+69.84%. See [original conclusion](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7630303190). Do not relabel its source or repeat its raw-data audit.
- e08 original PR Engine run 48845239833: 18 successes plus one cancelled macOS job; cause unresolved. Ordinary service release CI uses CGU128 and is not the default CGU1 performance gate.

## Independent shared candidates, not integrated

| Leaf | Public common → product | Actual completed gate | Pending default study |
|---|---|---|---|
| Tracking completion eligibility, inherited 9e426c48 | `be399348fc25a5041a51b5aee1afe8209c765aca` → `451ca27d5d907c74524a82aa1206e2859ddebc6c` | O0: parent 13 pass + the specified inactive-record counterexample; candidate 14 pass + 2 original integration tests. Ordinary CI 48904330589: 16 pass / 2 rule skips. | 48905304730: original Memory22/API6, independent AA→AB |
| Shared tick unchanged-millisecond shortcut, inherited 2b6909b6 | `8adf6251dcd740bae6691fce80611548a2cf115e` → `36d060c702686233685aa0a2077259e73378d810` | O0: both arms 2 pass; candidate 2 original integration tests. Ordinary CI 48904334205: 16 pass / 2 rule skips. | Same study, separate Memory/API jobs |
| Registered diagnostics owner, inherited cff134ef | `56a5a44cad20e2cca7fed0c9a7b3db1d508fa4c5` → `6d9285af261cac464fef3da811cc253d553c2172` | Exact original product patch and 7 common oracles restored; actual new gates pending. | 48906312842, independent Memory/API |

Measurement infrastructure: `38e6491f3ac4cb700a666f30396f745428b35a76` and `b81d260fd89569a5678c25510aa1983e60f3f63e`. Original d8df4941 helpers, default O3/ThinLTO/debug1/CGU1, counters, recovery checks, AA/AB schedule and thresholds are unchanged. Numeric tables go directly to logs. Raw observations are exported once without ELF/rlib/source archives; their manifests do not claim an independently rehashable binary body.

The Stats owner retains an extra Stats strong reference in every registered Record and can extend Stats residency. Its Record layout and end-to-end costs remain part of acceptance. TCP diagnostics scopes are per connection step, not necessarily per wire command.

## Inherited conclusions and remaining interpretation

- Admission R3 d504efec→dff1b5af: HOLD; e3827e2 readonly results preserve ordinary request Write SET and TCP4 Memory SET regressions. Do not reimplement bounded-turn reuse.
- Lua LRU key 327449d6→b32d5ce9: HOLD; the same original results preserve ordinary TCP4 Sync GET regressions. Do not hide them behind Lua-only gains.
- D complete on-demand leaf f7ca6758→c75287c8: general performance adoption HOLD. Final `89cdb8b3e4bedb28a28ee3a1248743f9eaa0838d`, `research/pr158-session-d/resume-20261211-2305/on-demand-study/FINAL-20261212.md`; original study 48854468538 / independent audit 48903074435. One fewer unused TCP thread is real; ordinary-path, first-activation, memory and tail counterexamples remain.
- G final `81133709cef8c9e9c63b4469562fe337ca81f989`: TS binding 0a457b40, native packed, TWA and TopK Cow candidates remain HOLD; accepted HLL/TopK leaves are inherited.
- Default Completion 4b02be63 / 48861782019 and worker 80aaf7fc / 48875567603 completed six panels each; final numeric adoption judgments have not been located. Do not repeat the product runs or substitute another leaf's result.
- Zero R4 5c45bdab→54b5bb7d: existing run [48902017618](https://github.com/nazozero/nazo-state/actions/runs/48902017618) completed six panels successfully at 00:19:20 UTC. Execution success is not yet an adoption decision. No rerun or artifact reconstruction.
- Earlier 348 thread CPU, f0e Probe, 4d75 accounting and 9015 borrowed reply default screens remain unaccepted. Preserve their original AA/sample boundaries.

## Specialist coordination and lifecycle convergence

- C owns duplicate effects guard `d7553f347a775dc0c4da8552094f81f189e6fc17` and independent Counter layout `dd01a199969b252b028e69e1d91aa69b3b14075d`. The latter keeps size288/align8; real offsets indicate a low-bucket false-sharing mechanism, not a proven end-to-end improvement. No parallel A striping/layout experiment.
- F FULLRESYNC common `aca6bdb53ac2167894e7fb37ccae42582c77e28b` → `87d8f43210c72ba2df48f388221360455f16ebe1`: actual all/O0 parent late-body counterexample, candidate 2 pass + replication27 + cluster93. Further cfg gate pending. It serializes complete RDB publication with existing cold admission.
- Reuse F receiver revoke/poison leaves `927b04fbd64cb323a06c69271c90ed8ee40077c5` and `29e24e4c3947891dbaf5dbf73e648aed1f409675`, plus e26a002 corrected common shutdown fixtures. Original 4 positive / 3 retained service-owner counterexamples are not complete shutdown acceptance.
- A terminal candidate local `7ca56332734a864b648462f77dba90fd9238c1a1` is untested. It reuses the cold control mutex payload, adds no ordinary admission load, and keeps failed SAVE reversible.
- Successful shutdown hook: after persistence returns success, outside Shutdown.active, request Lua kill → permanent client terminal → receiver revoke → finish. Putting terminal inside active-locked finish creates an active/control ABBA with Lua completion.
- A is assembling those independent source leaves on e08. D owns explicit Lua stop/join; F owns all-generation receiver stop/join. A owns reactor/admission/bind error and normal-return cleanup. Revoke/socket close is not proof of joined threads or released EngineSource/Native leases. Combined correctness must be run after exact interfaces are frozen.

## Execution constraints / next actions

- Persistent host: `021e87936ed3`, boot `7e4f3f2f-26d4-4121-addc-b4cdeff7b326`; Rust1.100.0. Shared heavy lock `/workspace/scratch/nazo-state-pr158-heavy.lock`, inode265119; do not replace it.
- Actual local default full build on e08 failed: cargo101, rustc SIGKILL9, elapsed245.394s, child maxRSS7,635,512KiB, no service ELF. This is not a proven OOM diagnosis. No repeat or CGU/profile downgrade; full gates moved to isolated Actions runners.
- Native Git fetch works, push has no credentials. Verified small UTF8 Git blobs/trees are transferred directly between tools through the authenticated connector, then fetched natively and checked against the local full tree. No source archive/Base64/chunk relay.
- Next: read the currently running default numeric tables; keep rejected/inconclusive cells; accept only independently verified leaves. Join D/F cold owner interfaces, test the combined service shutdown/failed SAVE/Native first reopen, then run the actual default combined full-path acceptance. Never infer combined gains from isolated gains.
- Do not reconstruct the incomplete R4 archive, redownload existing raw archives, or create another PR. Keep this checkpoint small and reference existing evidence.
