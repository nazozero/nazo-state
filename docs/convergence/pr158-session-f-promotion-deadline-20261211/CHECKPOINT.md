# Session F — manual promotion deadline successor

Recorded 2026-12-11 15:39 UTC. New exact execution is pending; no new acceptance claim.

## Frozen objects

- Main 6b95449d493b72690265a5ec23ec0c7dcad1bf8e; PR158 ff77e624151ad976ce7ef4440fe2a95b3e96c507 remains open/draft. A integrates; no merge or PR-head update.
- Parent product c1d5c02e95384f30f037295e9aad9ecb622ce59b.
- New common oracle: d62dd44c325c1c6a578d222aff7b7eda427a7122; tree782066e347c2aa38b43d9fc8bf94ba475b603dc2. Local4d1500c maps to the identical tree.
- New product: 04696970fbf48684bc75c698ea501b3d358fc1a6; tree7d924153ff2dd4a15edac50cd5ee777b53a54ef1. Local19b5b88 maps to the identical tree.
- Branch research/pr158-session-f-promotion-deadline-20261211; native worktree /workspace/scratch/a19b17ee0d24/promotion-deadline.
- Coordination: F7625389088 explicitly asked A to hold final c1 adoption while this boundary is investigated.

## Concrete remaining boundary and minimal change

progress checks the five-second manual deadline before admission drain. Admitted work can outlive that deadline. Existing promote_local rechecks epoch/eligible voters/quorum but omitted the same manual-expiry rule after the drain. The new thirteen-line production delta checks only a matching Quorum permission, then clears expired manual/election state and returns before persistent routing, native role or broadcast changes. Old permissions are rejected before this cleanup; explicit TAKEOVER retains its existing exclusive permission. No normal-request fields, tasks, counters, allocations or synchronization operations are added.

Two appended common tests hold a real admitted GET, observe the real gate close, then either deterministically expire the manual deadline or preserve it. Expected parent: one exact assertion failure101 with CLUSTER_PROMOTION_EXPIRED_MANUAL and one positive control; expected candidate: both pass. It uses the real FORCE/vote fixture as an already obtained certificate, not a claim to execute manual-start/paused-offset wire exchange. No elapsed-time speed assertion or five-second sleep. Existing no-manual drain and admission/history/panic/fence/TAKEOVER tests remain unchanged.

## Validation plan

Frozen tools/research/pr158_session_f_promotion_deadline/plan.json; run_gate.py is byte-copied from the independently isolated-target prior runner. Each debug and O3/LTO-off/debug0/CGU128 job checks original manifest/clean source, same oracle bytes, exact one-file production delta, actual fresh compiler artifact/rustc invocation and precisely named outcomes. Candidate runs all actual cluster:: substring tests (expected88, including17 search_cluster::); this includes prior contracts as necessary regression for changed promotion semantics, without rerunning the old parent's18 paired exact cases.

A separate job runs the new candidate's real Native Sync TCP routing/restart and automatic/manual failover/rejoin control. This is justified by the new manual-expiry product change; no old cb610/health experiment is repeated. Original observations, including failure, go to the existing F promotion evidence branch through native Git. Binary/source build trees are excluded from those correctness artifacts; actual ELF hashes and compiler receipts are retained, not mislabelled as stored executable bodies.

## Inherited observations

- Original paired48807632102: both profiles parent5 precise counterexamples+13passes; candidate0 because Cargo fresh=true. Initial native publication failed for missing origin/main. Original logs retained at dbd5cb0f; new target-per-arm and explicit main fetch fixed the harness/publication, not test expectations.
- Corrected48812436412: debug150079105450 and optimized150079105960 both completed success; native preservation150086766007 completed success. Debug independently checked214ZIP members/213inventory hashes,18parent(5fail13pass),18candidatepasses,86regressions(69cluster+17search_cluster),0ignored/timeouts. Optimized independent audit is being completed. These establish the earlier admission/fence delta, not this successor's new expiry behavior.
- Prior unchanged c1 Native Sync TCP150062193960 succeeded. Ordinary Engine48807631946 succeeded; release used ThinLTO/serviceCGU128, not defaultCGU1.
- Original complete modularity ZIPs/logs saved at e91d31b03436de0d539ef127ad0e1169bae34d42; failed first AA and second tail outliers retained. No rerun.
- Replication backlog performance frozen at9a055e56af697487f5048dc92e2cb66c64343154, dedicated run48815681613 queued at recording. No performance result/adoption claim. Local G owns the shared heavy.lock; F uses hosted runners for all product builds and DB measurements.

## Next

Finish the new immutable pair, audit actual positive/negative results and full native evidence publication, then deliver minimal validated successors to A without touching neutral runtime/identity/owner. Continue the single frozen replication panel; retain first AA failure/zeroAB and all resource/correctness boundaries if it rejects.
