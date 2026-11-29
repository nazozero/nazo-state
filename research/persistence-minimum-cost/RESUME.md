# Persistence research delivery checkpoint

Issue #49; draft PR #55; branch `research/persistence-minimum-cost-20261130`.
Research delivered with a conservative adoption decision: preserve main/F baseline;
the two-file candidate is useful to evaluate by target workload, not a universal upgrade.

Baseline 306d40af3cbf2fa591ddc7735064078ce2000903.
Full matrix source 64edb1cb2b4b1203873b284272819c745368bd77.
Production journal/durable bytes unchanged since a7d808c; 71 additions / 22 deletions.
See REPORT.zh_CN.md and F_HANDOFF.zh_CN.md for the final result and exact patch.

Correctness: root debug/release/no-default, strict Clippy, 22 syscall-fault cases;
F b5ef6e8db9dd6e26e99fada09f953e92ec076ec0 + patch: 57 ordinary + 2 doc tests.
F later 07b1222ac2105819efd50929e14a01e288ea2a23 has identical 8 production/build blobs;
this is source equivalence, not a claim of another test execution.

Formal run46287709266, artifact15320674588, ZIP SHA256
cbbeb3d53d4b910f3598951789bc35bbae71fde4a64731bd483535ecdb90e64c.
75 main + 8 lifecycle complete; 7558 independent checks, zero errors.
All gains and regressions retained in evidence/formal. CPU paired medians improve,
but single-worker 64B tails regress in all three pairs and 4KiB throughput regresses
in all three. Mixed50 has consistent improvements. Rare Kevy tx2 second-scale
calls below the P99.9 frequency are separately retained, without causal attribution.

Full-matrix initial CPU profiling failed on runner event permissions (zero samples),
retained under evidence/formal/profiles-initial. A separate diagnostic run46289607711
at e8676080c37230c159f8a04925826ec27417c676 recognizes that perf error and uses the
already enabled optional runner sudo path, without kernel-policy changes. It samples
the exact same production/benchmark source and ELF; its small on-CPU sample counts
are not pooled with performance rows. See evidence/profile-followup.

Local C1/C2 pilots (12+12) and aborted CI first attempt46286095816 remain separate.
Readiness fix awaits PONG after own PID validation; both Redis/Valkey regression
runs observed two LOADING polls and then passed full recovered-state verification.

Scope: exact candidate/baseline durability equivalence. External controls share only
the explicitly documented successful sync + selected atomic-write contract;
error, corruption/repair and namespace differences remain. Real guest Linux/ext4,
warm page cache, no verified physical device, exclusive bare metal or power-loss test.

No additional tests or performance runs are pending for this delivery. Do not restart
completed campaigns or change the production candidate while merely updating docs.
