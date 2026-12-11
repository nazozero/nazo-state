# Session E continuation checkpoint

Snapshot: 2026-12-11 14:53 UTC / 22:53 Asia/Shanghai. This is an explicit recovery point, not a claim that every pending study or A integration has completed.

## Ownership and current integration

Session E owns JSON / Search / Vector. Keep separate E branches and worktrees; never push main or the PR head, open another PR, or merge. Main was verified at `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR #158 remains open/draft at `ff77e624151ad976ce7ef4440fe2a95b3e96c507`. A integrates the shared tree. Read new comments before acting.

Latest observed A tree: `e2bdf516a56862c7798bd9b96a7ad15668a1517a`, tree `18094a62d4f5104cdb11dd8d819a94f30450646c`, CI `48805100556` pending at the recorded observation. Source-only inspection confirms the original JSON7f65 and KNN1395 source/test blobs are present unchanged. E's ef94 capability chain is already an ancestor of the earlier A63ff tree. A's combination runtime validation remains separate.

A073d actual closure failures were reported in comments 7623984616 and 7624029553. Preserve them: without-search had an unconditional unused `expect` import; its correct guard covers `any(not(json), search)`. Three COMMAND COUNT fixture failures were 436/391/391 versus 461; the independent command-set model gives exactly those values after capability filtering. A e2 fixes the consumer import and catalog filtering rather than hardcoding observations. The older source-only review never implied 13 runtime suites passed.

## Product chain and disposition

| Product | Meaning | Current evidence / disposition |
| --- | --- | --- |
| `ef94acbc0f3a0d877c6518db33ef724d8eb6852d` | Search / public JSON capability independence plus deterministic existing TTL fixture | Normal CI48786746247 passed; four reduced feature closures actually executed; integrated into A ancestry. |
| `7f65b24ea6a9fffc1456b3972470570995577a36` | JSON query leaf optimization | Prior completed data inherited, no rerun; exact original source/test blobs integrated in A e2. |
| `1395340ae7d4c9235f27a489a42c68c9feec4766` | Search KNN prefix selection | Prior completed data inherited, no rerun; exact source/test blobs integrated in A e2. |
| `5699fc94e7710cb2545d1ae94d2f4383583ff3f3` | Query-local scalar cosine norm reuse | Sole parent1395. Normal CI48789349167 passed; exact O3 59 Search tests; 22-cell single-node study completed, cross-node AA rejected/AB0. E-only candidate. |
| `8aa3052c902ba23257fcc59b21bb217742c8c6cc` | Lazy in-place normalization in the existing owned query buffer | Sole parent5699. Normal CI48799029890 passed; exact O3 60 Search tests including6 cosine+5 selection. Incremental 5699-to-8aa single-node study pending; cross-node AA rejected/AB0. E-only candidate. |

Apply the new cosine product chain as `1395 -> 5699 -> 8aa`; 8aa is not an independent patch against1395. Never multiply ratios from the two separately hosted experiments into a claimed end-to-end result.

Older Vector6b5c, refresh82be and FieldBoxdb0 dispositions are unchanged: Vector has an AA rejection and zero AB; refresh has ordinary-path regressions; FieldBox has a query AA rejection and update/ordinary counterexamples. Do not resurrect or rerun those studies to remove negative results.

## Exact study state

- Ordinary capability research `6e7bd0a532184a21f5c3e124ebc6210091c7aa74`, run48793310835: **closed, partial measurements**. Reduced-AA48 passed, reduced-AB48 completed, union-AA48 failed, union-AB0. Both AA panels compare the identical full ELF; union-aa is a grouping label, not timing the union binaries. Six reduced/full ordinary cells have lower combined PSS in4/4 pairs, but no consistent throughput improvement. The failed server CPU gate remains0.9300898866 even though combined CPU was within bounds.
- Scalar cosine research `55bae966ce097f0d35f251edc27768e65172ee9f`, run48795292195: exact1395-to-5699. Single-node job150020518584 succeeded with88 preflight +176AA +176AB observations and64 separate finite RESP2/3 cluster correctness frames. All22AA cells and5TCP combined-CPU gates passed. All12 ordinary finite cosine cells improve throughput/CPU4/4, T1.197549–1.755585. Ordinary Embedded KV, zero-many, and several resident-memory controls retain adverse results. Six d256 cells plus zero-many are below the10k P99 interpretation floor. Singleton/empty improvements cannot be attributed solely to eliminating repeated norm work.
- Scalar cross-node job150020518536:16AA windows,57,223 queries,20 fresh cluster lifetimes,AB0. d256 T1.086390086 and CPU gates reject the identical-baseline comparison. This failure is immutable; successful single-node data does not change the overall mixed workflow result.
- In-place research `7b8f29c0d1ab262fc8019a875e0ef7247dc70d56`, run48802012398: exact5699-to-8aa. Optimized semantic job150042260123 succeeded. Single-node job150044787176 remains pending at this checkpoint. Cross-node job150044787012 stopped at the original AA gate:16windows/65,764queries/20lifetimes/AB0; d256 serverCPU1.055589984, combinedCPU1.056334194. No candidate cross-node performance comparison exists.

All dedicated performance profiles are explicitly O3 / LTO off / debug0 / CGU128, with actual compiler receipts. Normal CI release jobs instead use ThinLTO **with a service-package CGU128 override**, not entirely defaultCGU1. The correction and original logs are retained in `normal-ci-profile-clarification.json`; do not repeat the earlier ambiguous “default release” shorthand. Memory is resident process snapshots, not heap or peak. Three-node studies are separate primary processes on one isolated runner using loopback and Memory storage, not remote-machine or crash durability proof.

## Durable evidence and reproducibility

The E evidence branch is `research/pr158-session-e-evidence-20261211`. Published checkpoint `a393b01c49148f021f5eda6f3bb38b128afabb74` / tree `c371682caca8d84d22aa2d3cdcd0df10ee11206a` retains the completed ordinary study, scalar semantic/cross-node partial evidence, new in-place normal and O3 semantic evidence, and the profile correction. Prior `4ab2ba4b2f4bea6039ab8ce818ffa637d7a969e7` and `8e894d47ddb4f53e3d25303fe5fee43229c7af85` retain all inherited completed results and earlier CI evidence.

Prepared follow-up directories are `cosine-scalar-completed-v1` and `cosine-inplace-cluster-v1`. Each preserves all original non-ELF member bytes, source/build/metric records, immutable failure data, original complete-stream ELF hash receipts, and a portable independent numeric verifier. Derived ZIP/TAR containers are not identical original ZIPs. Excluded ELF bodies cannot be rehashed offline; verifiers explicitly count zero such rehashes and bind prior observations. Original scratch ZIPs remain available unless a later explicit space-reclamation receipt says otherwise.

## Recovery instructions

1. Check latest A–G comments, exact branch identities and run48802012398. Do not restart completed jobs.
2. Finish the pending in-place single-node artifact audit against exact5699-to-8aa and preserve all successful, rejected or partial windows. Do not retry AA, alter gates or discard counterexamples.
3. Publish the new complete packages and final scoped A integration review, with source-manifest entries updated only for actual changed files in the sparse E worktree. Verify full tree identity through API and local fetch. Notify A with concrete product chain, all adverse controls and the default-profile/combined-tree limitations.
4. A owns integration and its default/full-feature end-to-end validation. E does not merge main or the PR.

No local Rust builds, servers or performance workloads were run during this continuation. All builds and measurements use isolated Actions runners. Do not bypass the shared heavy.lock. Git shell push has no credentials; use the authorized GitHub Git-object path with per-blob and full-tree identity checks and a lease on the E ref.

Original E worktree `/workspace/scratch/8723926469fb/nazo-state-e` remains at3207 with inherited uncommitted JSON/Search/Vector work. Its tracked diff was rechecked unchanged:14,245 bytes, SHA256 `19e1b2bfbee6461e520146af67193b26e983ec5448f6bb3b2b0f0c4bbb3b6d08`, identical to the initial preserved patch. Do not reset or overwrite that worktree. Current continuation worktrees are under `/workspace/scratch/ac50cc343342/`, each on its own E branch.
