# PR 158 — session A continuation

Updated 2026-12-12. This checkpoint supersedes stale status prose, not original measurements.

## Current source

- Main `6b95449d493b72690265a5ec23ec0c7dcad1bf8e`; PR `c7218b734c300c207c6f69959338aad2eb4e9fb3` (adopted exact Task-scope repair), open/draft/unmerged. Only this PR and its research branches are authorized; no main push or merge.
- Inherited 9208 Engine [48958669619](https://github.com/nazozero/nazo-state/actions/runs/48958669619) and Redis [48958669712](https://github.com/nazozero/nazo-state/actions/runs/48958669712) passed. These are not global default-profile performance acceptance.

## Adopted / held

- B pop `9282c53e`, E JSON `7f65b24e` / KNN `1395340a`, G HLL `7ad07880` / TopK cache `6f3e7a08`: their product blobs match 9208. B/E/G completed specialist handoff. E cosine `5699fc94` is not integrated.
- H `39017612 + 3bac4cbd` hclean pair is integrated; preserve it together. No inference of global non-regression. Original evidence: [H final](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7645644549).
- Counter `c776ac89` / `b01b52aa`, controller `63e56b4c`: [48949984427](https://github.com/nazozero/nazo-state/actions/runs/48949984427), artifact `16607722606`, completed 126/126. Original gate6 = **FOLLOWUP_ELIGIBLE**, `performance_adopted=false`, no material harms. GET/SET/MIX paired throughput medians +1.036886/+1.163745/+1.816619%; server CPU -0.976371/-1.078973/-1.702164%. MGET did not qualify; GET/SET PSS +2.183152/+1.021758%. **HOLD**, no repeat of this panel. Cold alignment, observation/reset costs and current Embedded/combined evidence remain missing.
- C P5 `4b839b23`: S3 `be30233c` / [48948986221](https://github.com/nazozero/nazo-state/actions/runs/48948986221) retains Embedded GET and memory counterexamples; old Write geometry remains unqualified. **Not adopted**. D1 `59338429` / controller `5dd98237` / [48958203163](https://github.com/nazozero/nazo-state/actions/runs/48958203163) is already running; C owns final interpretation. Do not restart or modify its study branch.
- Lua typed/Task/affinity product `d8f3ac0c`, docs `5c099d22`: [48945389593](https://github.com/nazozero/nazo-state/actions/runs/48945389593), common 4 / candidate 29 and full/minimal/lua-only passed; default performance **HOLD**. It includes A/F prerequisites and diverges from 9208 at `f1b59373`; never replace the current tree wholesale.
- Lua Source failure fix `9208a473` is integrated. Healthy Task scope common `d3624652` / fixed `c7218b73` are independent direct children; [common 48960267753](https://github.com/nazozero/nazo-state/actions/runs/48960267753) has exact default owner tuple failure (2,2,4) vs (1,1,2); [fixed 48960274516](https://github.com/nazozero/nazo-state/actions/runs/48960274516) has default 250/250, TCP78/78, Embedded12/12. Fixed run completed 16 success / 2 skipped. A adopted the exact fixed commit with an expected-head protected fast-forward from 9208; the resulting PR runs are separate gates.
- F handoff `983ad443`: receiver `a8ca130d` (16/16), cluster `b3059185` (19/19 +94/94), fixed-phase `9e7f18eb` (4/4) are independently verified, not current-PR composition acceptance. Preserve FULLRESYNC background transition. private Weak/backlog remain **HOLD**. [F handoff](https://github.com/nazozero/nazo-state/pull/158#issuecomment-7644663534).
- G final `81133709`: TS binding `0a457b40`, Native packed, TopK Cow, TWA/capacity remain **HOLD**; cold stopped by the original rule, not unfinished work to rerun. [G checkpoint](https://github.com/nazozero/nazo-state/blob/81133709cef8c9e9c63b4469562fe337ca81f989/research/pr158-session-g-resume-20261211/CHECKPOINT.md).

## Additional Native research already measured

- Singleton `0140ca18` / `3213d1ca`: 378 default windows completed; Native SET +82.192/+79.175% versus the two parent aliases, but TCP4 mixed50 and Request mixed50 counterexamples remain. Not adopted globally.
- Bridge `1e41e9dd` / `5ae8467b`: 297 default windows completed; final report rejects adoption, including TCP GET and TCP4 SET all three blocks below both parent aliases. No repeat panel.
- Metadata shell R2 `2205a94c` / `f51e0ba4`: [semantic 48954322520](https://github.com/nazozero/nazo-state/actions/runs/48954322520) actually verified 268 positives / 2 mutants; Native81 and TCP135 default windows complete with adverse results. Commands stopped after 20 records, exit120, quiescent, no established cause; Request not run. Do not overwrite/reclassify partial results or infer adoption from artifact-build success.
- Existing small reports/audits are under `/workspace/scratch/9b095fa4a08b/native-{put-c776-ordinary-independent,service-bridge-ordinary-report,search-metadata-shell-r2-ordinary-independent}`. Their public handoff remains to be linked by the originating study. No raw artifact redownload/recomputation was performed for this continuation.

## Next actions / execution

- The c721 independent repair is adopted. Observe its new PR gates; preserve Source-failure and healthy retirement semantics when reconciling typed completion ownership.
- Reconcile current A/F/typed source in an independent candidate only; verify new composition before adoption. Keep rejected or unmeasured leaves out of the PR.
- Consume C D1 and EVALSHA's existing results. Freeze a current accepted combination before any main-to-PR default release acceptance; isolated improvements do not add arithmetically.
- Native Git and sparse worktrees reuse the existing persistent environment; shared heavy lock `/workspace/scratch/nazo-state-pr158-heavy.lock` is retained. Disk has less than 0.4 GiB free; do not repeat the known local stock-build SIGKILL or claim a changed CGU profile is default. Failed new clone was removed; source worktree shares existing Git objects. Heavy gates require an adequately provisioned isolated runner.
