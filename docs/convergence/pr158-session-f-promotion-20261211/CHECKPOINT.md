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

The common oracle contains nine new promotion tests and the nine existing election tests with a real runtime binding. Expected parent results are five precise assertion failures and thirteen passes; candidate must pass all eighteen. Compilation failure, zero matches, timeout or an unrelated panic is not an accepted counterexample. Initial execution and subsequent corrections are recorded below.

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

## Actual checkpoint — 2026-12-11 15:21 UTC

- Paired run 48807632102: both debug job 150062193967 and optimized job 150062193372 accepted all 18 parent observations (5 specified counterexamples, 13 passes). Each candidate build was correctly rejected as Cargo `fresh=true`; zero candidate exact tests ran in that paired attempt. Preparing both worktrees before a shared target build allowed stale reuse. The harness now gives each arm its own target directory. Frozen product, oracle, profile and assertions are unchanged.
- Ordinary Engine CI 48807631946 succeeded: correctness job 150062193288 actually executed all nine new promotion tests and all nine existing election tests successfully. Release correctness job 150062192609 also succeeded (ThinLTO with service CGU128 override, not default CGU1). Optimized-correctness and native-service jobs were skipped. This is independent candidate evidence, not a successful paired optimized run.
- TCP job 150062193960 succeeded at study 7abb361a / tree 42e7bd04. Native Sync routing/restart plus four-node failover/rejoin/manual checks preserved data and slot ownership, including RESP2/3, MOVED/ASK, CROSSSLOT, and pubsub. TCP artifact 16532414786 SHA256 4176c57fa020fd886eabeb07746f1237ff6032c8343be94dff6ccf7066870edb (289550 bytes). The unchanged TCP gate is inherited without rerunning.
- Debug artifact 16535405588 SHA256 6e8829b89fbaa8419f6df57fd86bd2b50dd0074dff6ab0e8873938abdb0c4e72 (190974 bytes); all 132 inventory entries verified, no missing/error, ZIP CRC valid. Optimized artifact 16535685542 remains preserved by the follow-up native job without claiming an independent local checksum here.
- Initial evidence job 150065945639 failed because shallow checkout lacked refs/remotes/origin/main for source_manifest.py freeze. The follow-up fetches that reference explicitly and preserves both original run artifacts and new observations. Failure is retained; first publication is not claimed successful.
- Around 15:09 UTC the executor lost recent scratch mounts, including this worktree and unfinished replication performance tools. Published product/tests/study were recovered by native Git clone with exact tree verification. Uncommitted harness/performance implementation was not saved and is not claimed recovered; the small harness fix is reapplied, and unfinished performance tooling is being reimplemented from its frozen design. No encoded or fragmented workspace transfer is used.
- Completed modularity evidence is now safely committed by native runner Git: branch research/pr158-session-f-modularity-evidence-20261211 at e91d31b03436de0d539ef127ad0e1169bae34d42, tree ed9dcd9b33872e972f5984937eb6f2dae24d51d7. Both original ZIPs and job logs match frozen sizes/hashes; replayed 4889 and 12201 checks reproduce historical audits. No benchmark was rerun. Attempt-1 AA failure and attempt-2 tail outliers remain retained.
- Next: complete isolated-target paired gate, inspect actual candidate counts/profile/build identity and native evidence publication, deliver validated cold-path change to A. Replication backlog performance remains a separate incomplete panel.
