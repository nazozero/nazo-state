# C: independent MGET callback acceptance, 2026-12-12

- Parent: `e08ec3a4984c6d04eddd08bce13f3b87a95b2f20`.
- Product: `5b8d62b06a495fdf238ff95356f24bc67c4725d8`, direct child of parent;
  Adapter::native_read_many forwards FnOnce/R and removes the unused alias.
- Branch: `research/pr158-session-c-mget-callback-20261212`. Acceptance candidate
  is the eventual `GITHUB_SHA`; its commands.rs blob must equal the frozen product.
- Controller inherited from `8f1d5b4b1f85aedf23ddc5591bc9a94ea3881b36`.
- Common oracle retained byte-for-byte:
  `873041c287334744333d2798e69f18b371ea46c2f280168b3d79ce13e6dfb88b`.
- Planned evidence: one isolated ubuntu-24.04 x86 job, original default release
  profile/features and one absolute build path. Parent build/oracle failure stops
  before candidate build. Then MGET build/oracle; 12 unchanged Memory cases,
  shared AA four pairs plus MGET AB four pairs each (192 windows), no overlap.
- All AA failures, negative pairs, whole-batch P99, service/client/total CPU,
  RSS/PSS and client saturation remain evidence. Reactor topology is recorded
  without the Counter layout probe or layout eligibility gate. No ARM job yet.
- Boundary: ordinary MGET; GET and three-argument SET bypass this callback.
  Retain TCP26, D on-demand and A admission/Probe/Stats-owner counterexamples.
- Risks: callback monomorphization may increase code/build memory; ThinLTO may
  already remove erasure. The common oracle does not replace callback-specific
  correctness gates; no performance or correctness adoption is claimed.
- Static receipt, 2026-12-12 09:42:54 +08:00: AST and workflow structure passed;
  `--check-plan` confirmed 12 cases / 192 windows / parent+mget;
  `--check-readers` passed 2 positive and 15 rejection cases. Inherited Cargo
  readers, Cargo flags/profile/freshness checks, oracle, process sampling and
  quantile functions retain their original behavior;
  independent read-only review found no blocking discrepancy.
- Build resources: each default Cargo command is wrapped by a fresh Python
  process; its sole child and waited-for descendants supply CPU and max RSS.
  `logs/build-ROLE.resources.json` survives normal/nonzero exits; missing or
  invalid timeout/group-kill receipts are reported explicitly. Max RSS is not
  a concurrent process-tree RSS sum. Parent builds dependencies and MGET reuses
  them, so total build resource ratios do not isolate callback compilation cost.
- Resource wrapper receipt, 2026-12-12 09:50:39 +08:00: harmless Python children
  with exit codes 0 and 7 both produced valid resource JSON and propagated their
  exit status; both retained the wrapper's process group. AST, exact inherited
  Cargo argv, plan (12/192) and readers (2 positive / 15 reject) passed again.
  These controls are not product build measurements.
- Status: controller draft only. No service build, correctness execution or
  performance window was started for this controller; no commit or publication.
- Next: root reviews static evidence, updates source-manifest if needed, commits
  and publishes the frozen controller. A owns final integration.
