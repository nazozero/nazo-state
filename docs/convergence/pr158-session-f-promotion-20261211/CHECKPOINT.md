# Session F — automatic promotion continuation

Recorded 2026-12-11 14:52:17 UTC. This is an active checkpoint, not an acceptance claim.

## Identity and coordination

- main: `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`.
- PR #158: `ff77e624151ad976ce7ef4440fe2a95b3e96c507`, open/draft. A integrates; F does not merge or advance the PR branch.
- F takeover comment: 7623847487; publication/coordination: 7624206285. A's neutral-runtime and Cluster-only binding constraints from 7623480900 still apply.
- Work directory: `/workspace/scratch/a19b17ee0d24/cluster-promotion`.
- Product branch: `research/pr158-session-f-cluster-promotion-20261211`.
- Previous F promotion worktree was clean at `cb6109a5`; its reflog contained creation only. No saved automatic-promotion candidate or new tests existed. Existing dirty F worktrees were preserved.

## Frozen source pair

| Object | Published commit | Tree |
|---|---|---|
| Common oracle parent | `90e8903944216a7baa6a19cdaa44ac0c41026c92` | `50637db6e4c39e9b83129210a10357362736443e` |
| Product candidate | `c1d5c02e95384f30f037295e9aad9ecb622ce59b` | `c1cf36aa201f79f23d55dec235fb6c9ac54ffbc2` |

Local commits `414b7ce794a908bb84eae772bf88bcf0138cdc0e` and `c329536648a261e2f7da4d7be7cbbe12d3b80b58` map to those identical trees. Native Git fetch independently confirmed the published tree. Native push failed because the executor had no GitHub credentials. Files were passed directly between authorized tools as UTF-8 deltas, without model-context source/archive/binary transfer or workspace migration.

The common oracle contains nine new promotion tests and the nine existing election tests with a real runtime binding. Expected parent results are five precise assertion failures and thirteen passes; candidate must pass all eighteen. Compilation failure, zero matches, timeout or an unrelated panic is not an accepted counterexample. Nothing has executed yet at this checkpoint.

## Product boundary

Only `cluster/failover.rs`, `cluster/bus.rs` and the source manifest differ between the pair. Actual automatic quorum promotion enters the existing service transition, drains admitted work, and rechecks epoch, eligible voters and quorum. Shared publication is fenced on incomplete local save/role publication; Pending drafts keep their transaction owner. Direct/EXEC TAKEOVER does not re-enter admission. Local publication completes and releases the gate before peer broadcast. Already-fenced progress returns before changing election/manual state.

No new request-path fields, tasks, indexes or synchronization objects. This is a correctness/cost-boundary claim, not measured throughput improvement.

## Validation in progress

- Frozen plan: `tools/research/pr158_session_f_cluster_promotion/plan.json`.
- Isolated workflow: `.github/workflows/pr158-session-f-cluster-promotion.yml`.
- Each debug/optimized job performs native Git checkout, compilation and exact parent/candidate tests in one runner. Optimized is O3/LTO-off/CGU128, not the default ThinLTO profile.
- Candidate cluster regressions and real native Sync TCP routing/failover are separate gates. Pending TAKEOVER unit coverage is the actual EXEC lock/publication context, not full Session/TCP EXEC.
- All original results, including failures, are retained by the workflow and copied with native Git to `research/pr158-session-f-promotion-evidence-20261211`.
- Executor disk was about 200 MB free, insufficient for a complete build; no local compiler, database or benchmark load was started. Existing raw evidence and unfinished files were not deleted.

## Inherited results, not rerun

Cluster transition/UPDATE product `cb6109a5` and evidence `0a829336`; Sentinel incarnation `83d3524d`; capability `b266f875`; health `d32fd2cd` remain separate accepted evidence with their existing limitations. They do not establish this successor's acceptance.

Replication backlog candidate `03faf3de748948bbdf0a33b5de83edbedd969618` has exact Engine CI 48799332549 success: seven named backlog tests actually passed; service lib 174 passed/1 environment ignore, optimized/native-service skipped. Real replication performance has not executed. The old incomplete driver is preserved; a separate eight-cell completed-replication panel is being prepared.

## Next actions

1. Publish and run the frozen common oracle; preserve and correct any common fixture/build failures identically on both arms.
2. Independently inspect exact results and candidate TCP observations, then deliver only the validated delta to A.
3. Finish the existing replication performance panel and preserve the two completed modularity attempts without rerunning them.
