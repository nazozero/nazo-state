# Session F manual-deadline successor audit

Run `48816062325`, study `1165f59b601128f7c2172afa6d7375c2baf7ea07`.
The paired arms are common oracle `d62dd44c325c1c6a578d222aff7b7eda427a7122`
and candidate `04696970fbf48684bc75c698ea501b3d358fc1a6`.
Only existing observations were read; no product compilation or tests were rerun.

## Frozen original archives

| Scope | Artifact | Bytes | SHA-256 |
|---|---|---:|---|
| debug | 16538374368 | 216359 | `cbdc3d76f3cef7025b15381870410bff7025ef659bb266a9bfdcd42844915002` |
| optimized | 16539862751 | 217626 | `ff2dec516a95e68df55755a784d14cef6b9c281d568a7934eed4cb3a469617dc` |
| TCP | 16539726241 | 309406 | `06097c2f7ace3858c4249bd29758c36f51b54d7ff50ea47e8aaab0e4a8356dec` |

The ZIP files were transferred intact from GitHub's artifact download tool to
the filesystem. Their size, GitHub digest and CRC match. No ZIP was extracted,
reconstructed, modified or passed through model context.

## Exact counterexample and regression

Both profile audits pass. Each arm executes only the two new exact tests:

- `cluster::promotion_tests::automatic_promotion_expires_manual_election_after_admission_drain`:
  parent exits 101 with `CLUSTER_PROMOTION_EXPIRED_MANUAL`; candidate passes.
- `cluster::promotion_tests::automatic_promotion_keeps_valid_manual_election_after_admission_drain`:
  parent and candidate pass.

Each candidate additionally passes all 88 tests selected by `cluster::`:
71 names in that namespace plus 17 `search_cluster::` names. There are no
timeouts, ignored tests or zero-test acceptances. Both arms compile with
`fresh=false`, distinct targets and verified source/profile/features/actual
rustc receipts. Debug is O0; optimized is O3, LTO off and CGU 128.
Each paired ZIP has 86 members and all 85 inventory entries match.

The inherited frozen auditor is unchanged. Replay with
`audit_promotion_archive.py`, the relevant `deadline-{mode}-48816062325.zip`
and `-artifact.json`, `--parent d62dd44c325c1c6a578d222aff7b7eda427a7122`,
`--candidate 04696970fbf48684bc75c698ea501b3d358fc1a6`,
`--exact-count 2 --parent-counterexamples 1 --regression-count 88` and
`--mode debug` or `--mode optimized`. Use the native promotion-deadline Git
checkout and its `tools/research/pr158_session_f_promotion_deadline/run_gate.py`
for `--repository` and `--runner-source`. The runner SHA remains
`9cf676b542c3e13c86d054924d8016315b4870e111531d746a8508a682237162`.

## Real native Sync TCP scope

`deadline-tcp-48816062325-audit.json` records
`correctness_scope_passed=true` and `inventory.complete=false` separately.
The actual default-feature debug executable was freshly built at the study
commit/tree. All production inputs in `Cargo.toml`, `Cargo.lock`, `src/` and
`crates/` are identical to the frozen candidate; all nine helper/build input
hashes match native Git objects.

The raw wire records contain 74 routing/restart observations and 95
failover/rejoin observations. Independent checks establish the acknowledged
write, new master's retained value, old master's replica rejoin, ordinary
`CLUSTER FAILOVER`, reversed roles and retained value. The routing fixture has
three Nazo nodes and restarts the key's owner, whose identity and value remain
unchanged. All seven native WAL files are present and inventory-verified.

The TCP inventory declares 40 files; 33 stored files all match. The seven
missing entries are zero-byte native `db/.lock` files with the empty-file SHA.
The actual job log records `include-hidden-files: false` and 36 uploaded files
(33 inventoried payloads, inventory, build JSON and source receipt). No lock
file has been reconstructed. Preserve this boundary when describing evidence.

Replay the independent TCP checker from this directory:

```sh
python3 audit_promotion_tcp_archive.py \
  --archive deadline-tcp-48816062325.zip \
  --metadata deadline-tcp-48816062325-artifact.json \
  --repository /workspace/scratch/a19b17ee0d24/promotion-deadline \
  --study 1165f59b601128f7c2172afa6d7375c2baf7ea07 \
  --candidate 04696970fbf48684bc75c698ea501b3d358fc1a6 \
  --job-log deadline-tcp-48816062325-job.log \
  --output deadline-tcp-48816062325-audit.json
```

The initial TCP auditor overreached by requiring all three routing nodes to
have been restarted. The frozen fixture restarts only the owner. That failed
audit is retained in `deadline-tcp-48816062325-initial-auditor-scope-error.json`;
the corrected checker verifies exactly the exercised owner restart and keeps
the original observations unchanged.

## Workflow status and limits

`deadline-48816062325-jobs.json` freezes the debug, optimized, TCP and native
evidence-publication jobs as completed/success, including preservation job
150101421937. Ordinary run 48816062453 has successful correctness and
release-correctness jobs; its optimized-correctness/native-service jobs are
skipped. No formatting or fixture failure was observed in those jobs.

Executable bytes are excluded from these archives, so server/libtest/client SHA
values remain runner receipts. The experiments establish these correctness
contracts, native Sync restart and ordinary failover; A's adapted source,
power loss, forced deadline expiry over TCP and performance require their own
evidence. The deterministic deadline expiry is established by the paired
real-admission unit oracles.
