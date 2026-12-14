# A H48–53 integration: 2026-12-14

## Frozen scope and inputs

- Owner request: continue #158, embedded only. No new researcher, PR, force push, merge or main update. H owns rus/hpi; this A uses its independent cloud workspace.
- Main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; previous PR: `6b432b0065d52438a7c7817c4109a61039243807`; previous A checkpoint: `80e4671825a6a35a219ad7817c44dbb8b0cb6ec1`.
- Previous PR Engine 49134570794 and Redis 49134570836 passed. Prior A performance panels remain disqualified by observed foreign compiler/benchmark interference. No old windows were reclassified or reused as performance acceptance.
- Reviewed H source: H48 `6fce96ce18c3c605b76eec4b2ea9ca23e97f36e5`, H51 `10f3aeae2a7b5e19a3b21b3e184ef117b1d5eed0`, H52 `5a17a6f5f673b24b24247990b629baaecc62acf3`, H53 `43a87f8bd2de606fafb4aedf7dcdf909d2ee2f7a`. These are four production commits; no separate H49/H50 diagnostic is adopted.
- The H48 parent `5e5a117d` has exactly the same src/tests trees as previous PR. The H branch's server tree is older; only the src/test delta is integrated. A tracking ownership, borrowed arguments, teardown and O(1) memory admission remain. Rebuild source-manifest from the combined tree.

## Independent review

1. H48 keeps the original guard and lookup through installation. Field-expiry dispatch calls the stream parser only for stream encodings; all calls to `tracked` were checked.
2. H51 resident insertion requires proven vacancy, fitting width, existing capacity, no observers/catalog metadata and no deadline. It accounts the actual owner allocation, including a wide row's independent Box. Snapshot expiry uses a clock request made only for a matching dated row.
3. H52 key directions saturate separately at u32::MAX; overflow and overlapping observation use the shared modulo correction. Collection compares both monotone directions rather than a cancelling net sum. Direct compact removal preserves notification before removal; an undated nonmetadata row does not need deadline or catalog publication.
4. H53 open/close serialize under the phase mutex without taking row locks. Lane CAS orders publication against closure; a stale CAS either fails or publishes into a compatible current phase. A closing lane is sealed before its delta is folded. Scalar growth during a transition is incorporated by one final RMW, not overwritten. Scalar release cannot cross ACTIVE without closing. Admission reads close an active phase before returning and never return the tagged scalar. A decreasing phase records the preceding high point; mixed scalar releases record their pre-decrease total. The existing project contract requires 64-bit address space.
5. GETDEL validates and removes under the same exclusive table guard. A catalog, key observer/access metadata, dated compact bank or incompatible layout uses the existing tracked/indexed path. Persistent backends retain their journaled default implementation. Wrong type/rejection/unwind precede removal; escaped bytes are decoded after ownership transfer.
6. Complexity cost is explicit: eight allocation lanes, a phase mutex and thread-local hints; approximately 520 B additional fixed allocation per instance versus H52. Closing/querying an active phase has bounded eight-lane work but can contend. Full usage reports now collect key directions too. Gains in H's separate library panels do not qualify this full product or eliminate these costs.

## Local correctness before publishing

- Rust 1.100.0, integrated fixed-clock/search library: 275 passed, 2 ignored (pre-existing ignored controls). Initial byte_memory subset: 71 passed.
- byte_memory/databases/storage_capacity integration tests: 12 passed, including WAL health/recovery capacity checks.
- Four concurrency controls repeated 12 times each: 48/48 passed. They cover more concurrent writers than lanes with physical table accounting, previously unobserved peaks, opposite-direction races with query overlap, bounded nonempty key/payload observations and exactly one GETDEL owner.
- Added opaque-catalog GETDEL checks passed 2/2 in the reduced persistence build (debug/test debuginfo=1, assertions enabled).
- fmt and source identity checked locally; exact new-head CI and full default-release performance still pending. No performance pass is claimed in this checkpoint.

## Performance continuation

- Build unchanged main, previous PR and the exact integration using `cargo build --release --locked -j2 -p nazo-state-server --bin nazo-state-server --message-format=json` with unmodified profiles, Rust 1.100.0. Preserve feature/compiler receipts, product and driver hashes.
- Prior A embedded.rs/sessions.rs/life.rs drivers are inherited. Only the fixed CNB affinity constants in sessions/life are replaced with A_CPUS. owners.rs adds public new-key SET and prefilled GETDEL with checked returned values and complete final-state verification.
- Use deterministic randomized/reversed pairs, a same-binary PR A/A, CPU time, sampled full-call P99/P99.9 and process PSS. Compile all products before any measurement; run serially without H's resources. 4KiB/GET cells are final integration acceptance, not a duplicate optimization investigation.
- H's reported 4KiB variable-write, GET tail, small-working-set PSS and frequent-observation counterexamples remain open until this combination is actually measured. TCP remains subsequent work.

## H54 independent late increment

- H handoff `7683761154`, source `6ae59a02cf52faf9a8b3e85d34f27c78c1c45dc9`, was reviewed after the H48–53 integration `e8708cc5b0f88b129fca03f1e0c6f8d15989710c`. Only its two production files and widening test are applied; A service changes remain intact.
- `Table`/`Rows` grouping and lookup order preserve the same short/heap/long selection, matched-row clock evaluation, and TTL semantics. No new fields, threads, owners or deferred release are introduced.
- Compact width migration uses the bucket returned by the existing insertion, including after table growth, to restore access stamps and no-evict bits. Deadlines are moved under the same exclusive guard. The two width maxima now share one scan; destination dispatch is outlined. No raw layout casts depend on the reordered fields.
- The physical concurrent-owner control now uses 4096/4097-byte values. Integrated Rust 1.100.0 fixed-clock/search library: **276 passed, 2 existing ignored**. Five allocation/key-count/GETDEL/widening controls repeated 12 times: **60/60 passed**, with one executed test verified for each invocation. Formatting passed.
- H54's own Engine `49186327883` has 16 successful jobs and 2 intentionally skipped jobs; this does not substitute for the new integration's full PR CI.
- H54's separate performance gains are not extrapolated. Small-value tails, single-caller GETDEL and fixed instance accounting overhead remain acceptance observations to measure.

## Default release build boundary at 2026-12-14 01:01 UTC

- Two unchanged previous-PR default release attempts on A's 9.7 GiB cloud executor failed while compiling `nazo-state-server` with SIGKILL. The second used one Cargo job and disabled build pipelining; neither changed opt-level, ThinLTO, codegen-units=1 or debuginfo=1. No performance windows were run.
- Previous A's iqu cloud environment is confirmed closed. A prepared a separate 8-CPU/16-GiB CNB environment `cnb-hap-1k9p0tcbj-001` for default release acceptance. rus/hpi remain untouched despite H's later release notice. No local Docker was used.
- Continue with exact-source/compiler receipts and all builds/linkers completed before timing. A's previous contaminated panels remain disqualified. CI release-correctness uses its existing service codegen override and is a correctness gate, not evidence of unmodified default-release performance.
